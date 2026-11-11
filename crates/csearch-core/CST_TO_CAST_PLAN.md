# CST → CAst Pipeline — Refactor Plan

_Written 2026-08-09. Picks up from the current `simplified_ast.rs` (302 lines)._

The core issue with the current code is that it does two different things
at once: translating the CST into a Rust tree, and simultaneously deciding
which C constructs to keep. Those two concerns have different change-drivers
and are harder to understand and test when coupled. This plan separates them
into three explicit stages.

---

## Module layout

```
src/cast/mod.rs        owned AST types (replaces simplified_ast.rs)
src/cast/print.rs      CAst → C source        (pretty-printer)
src/cast/dump.rs       CAst → indented tree   (debug + structural equality)
src/lower.rs           stage 1: CST → CAst
src/normalize/         stage 2: CAst → CAst  (one file per pass)
src/abt.rs             stage 3: normalized CAst → (RecExpr<CSubset>, SpanTree)
```

**Revised 2026-08-15.** Stages 1 and 2 were originally planned as
`src/cast/lower.rs` and `src/cast/normalize.rs`, which left stage 3 as the only
top-level stage. They now sit beside `abt.rs`, so every stage is a top-level
module and `cast` is purely the tree the stages pass between plus the two ways
to render it — nothing in `cast` rewrites. `normalize` is a directory with one
file per pass, since it is the module that will grow with every construct
desugared.

`abt.rs` already had the right intent ("CAst → RecExpr lowering") — this
makes the layer it lowers *from* explicit. Loop normalization moves out of
`abt.rs` into stage 2; slot binding stays in `abt.rs` since it is the only
e-graph-specific part.

---

## Stage 1 — `lower.rs` (CST → CAst)

**Contract:** total, never panics, never silently drops, performs *no*
semantic rewriting.

- Entry point: `lower_translation_unit(&Tree, &str) -> TranslationUnit`
  — no `Result`.
- Unmodeled constructs become `Unsupported { kind: String, span: Span }`
  variants on both `Statement` and `Expression`. A separate walker can
  collect them for diagnostics without polluting the main path.
- **Model, don't desugar.** Compound assignment stays `+=`, `for` stays
  `for`, multi-declarator `int a, b = 2;` stays one node.
- Coverage target: literals, unary/binary/compound-assign/ternary/call/
  index/member/cast/sizeof/address-of/deref/inc-dec; declarations, if,
  while, do-while, for, switch, break, continue, return, blocks, labels;
  function definitions, globals, typedefs. Preprocessor starts as
  `Unsupported`.
- **Every node carries a `Span`.** This unblocks `CAnalysis::Data`'s span
  set, which is currently filled with an empty `SmallHashSet` on every
  node (`analysis.rs:47`) because the AST has no spans to provide.
- Declarators are handled recursively: `pointer_declarator` wraps an inner
  declarator, so unwrap to `(name, pointer_depth)` rather than asserting
  the node is an identifier.

**Tests:** snippet → AST; assert no `Unsupported` for in-scope constructs;
run over a corpus of real C files asserting no panic.

### Known bugs — all fixed in steps 1–2

- ~~`child_by_field_name("rhs")`: the C grammar field is `right`. Every
  `a = b` assignment panics.~~ Fixed; `plain_assignment_lowers` pins it.
- ~~The `"identifier" | "pointer_declarator"` branch calls
  `extract_identifier`, which asserts `kind == "identifier"`, so
  `int *p;` panics.~~ Fixed by `unwrap_declarator`, which recurses
  through pointer/array/function/parenthesized declarators and returns
  `(Identifier, pointer_depth)`.

Two more found while doing the work, both **silent mistranslations**
rather than panics — worse, since they produce a confidently wrong tree:

- `process_expression_statement` matched `assignment_expression` without
  reading the `operator` field, so `a += b` lowered to `a = b`. Now
  `Unsupported` until stage 2 desugars it.
- `extract_number` was `text.parse::<i64>().unwrap_or_default()`, so
  `0x1f`, `010`, `42u`, and `1.5` all lowered to the constant `0`. Now
  parses by radix and suffix, and returns `None` (→ `Unsupported`) for
  floats and overflow. See the `i32` narrowing note in stage 3 for the
  same failure mode waiting one layer down.

---

## Stage 2 — `normalize.rs` (CAst → CAst)

**Contract:** semantics-preserving, idempotent, never introduces
`Unsupported`. Each pass is a standalone `fn(TranslationUnit) ->
TranslationUnit` that can be tested and enabled independently.

Passes, in order:

1. `split_declarations` — **dead, remove.** Stage 1 already emits one
   `StmtKind::Declaration` per declarator, so `int a, b = 2;` arrives here as
   two `Statement`s. The pass is the identity *correctly* rather than
   vacuously, and an identity function cannot guard the invariant either — that
   belongs in a stage-1 test.
2. `desugar_compound_assign` — `a += b` → `a = a + b`. **Done 2026-08-27**, the
   first pass with a body.
3. `desugar_incdec` — `i++` → `i = i + 1`. **Done 2026-11-09**, on top of
   the statement-form `StmtKind::IncDec`. Shares `is_duplicable_lvalue` with
   pass 2; value-position increments never reach it. Mutation-tested: removing
   the guard fails `declines_when_the_target_is_not_a_bare_variable`.
4. `for_to_while` — `for(init; cond; step) body` → `init; while(cond) { body; step }`.
   *Done 2026-11-11*: `continue` becomes `step; continue;`; declines on opaque bodies and name reuse.
5. `hoist_declarations` — every local declared at the top of the function body,
   initializers left behind as assignments. Unblocked; nothing written.
6. `flatten_blocks` — collapse redundant nested compounds. *Blocked:*
   block-as-statement.

**The blocked three are the same shape as pass 2 was.** Each rewrites a
construct stage 1 lowers to `Unsupported`, which discards the operands, so each
needs its construct modelled first. That is what step 4's on-demand widening is
for, and starting stage 2 is what demanded it.

### `desugar_compound_assign` — done 2026-08-27

The guard is `is_duplicable_lvalue`, and today it admits only
`ExprKind::Variable`. The trap is the *lvalue expression* having a side effect:
C evaluates `E1` once in `E1 op= E2` and the desugaring evaluates it twice, so
`arr[i++] += 1` would increment `i` twice. Every other lvalue form C has —
`arr[i]`, `p->f`, `*p` — is still `Unsupported` in stage 1, so it arrives as an
opaque node whose contents the pass cannot inspect. Declining is sound;
rewriting wrongly is not.

What the guard is *not* for: `a += g()` where `g` modifies `a` is already
unsequenced in C, and `a = a + g()` is unsequenced in exactly the same way. The
right-hand side is not the problem.

Grouping falls out of building a tree rather than splicing text: the whole of
`rhs` becomes one operand, so `a *= b + 1` builds `Mul(a, Add(b, 1))` and prints
`a = a * (b + 1)`. Note that the printer parenthesizes by *tree shape*, not by
arithmetic — `a += b * 2 + 1` prints as `a = a + (b * 2 + 1)` even though `+` is
associative, because `a + b * 2 + 1` re-parses as a different tree.

Mutation-tested, all three caught: removing the guard, swapping the synthesized
operands, and dropping the recursion into loop bodies.

`no_pass_is_implemented_yet` is replaced by `the_contract_tests_are_not_vacuous`,
which holds a list of the passes that do real work and asserts each one actually
rewrites something in `CORPUS`. It inverts the old test rather than deleting it:
the old one pinned that the contract tests were vacuous, this one pins which
passes have escaped that. When the list matches `PASSES` in full, it can go.

**Soundness traps — document these in the pass code:**

- Passes (2) and (3) duplicate the LHS. `arr[i++] += 1` evaluates the
  index twice after desugaring. Restrict both passes to side-effect-free
  lvalues initially and leave the rest as-is.
- Pass (4) breaks `continue`. In a real `for`, `continue` still runs the
  step expression; the naive `while` translation skips it. Guard the pass
  on "body contains no `continue`", or hoist the step into a
  `continue`-aware form.

**Tests:** before/after C snippets compared through the printer; plus an
idempotence property — `normalize(normalize(x)) == normalize(x)`.

---

## `print.rs` (CAst → C source)

`print(&TranslationUnit) -> String`, emitting valid, compilable C.

This pays for itself in three ways:

1. Golden tests read as C instead of as `Debug` output.
2. Round-trip property: `lower(parse(print(ast))) ≡ ast` (up to spans)
   — catches whole classes of stage-1 bugs cheaply.
3. The normalized C can go directly into the dissertation as a figure
   showing what the reduction does.

---

## Stage 3 — `abt.rs` (normalized CAst → e-graph)

**Contract:** fallible — the *only* lossy stage.

- Entry: `lower_function(&Function) -> Result<(RecExpr<CSubset>, SpanTree), UnsupportedError>`
- `Unsupported` nodes in the input → `Err` carrying kind + span.
- Constructs outside `CSubset` → `Err` likewise.
- Slot binding for params and locals lives here.
- `SpanTree` is built alongside the `RecExpr` so `CAnalysis`'s span set
  finally gets populated (currently always empty, see `analysis.rs:47`).

### The encoding — decided 2026-08-18

A function body is a **vector of tuples**, `(instruction, forward
dependency)`, bound as a whole by `MultiBind` over the body's value names.
The vector is uploaded in post-order: a consumer is built before the tuple
pointing at it, so every edge points one way and the graph is acyclic by
construction.

**What goes into the vector is the transitive closure of the dependency
relation, not just the direct edges** — clarified 2026-08-22. The tuple stays
arity 2: one instruction, one dependency. The closure shows up as *more
tuples*, one per edge of the closure. For `a = f(); b = a + 1; c = b * 2;` the
vector holds `(c, b)` **and** `(c, a)`, as two separate tuples, rather than one
`c` tuple naming both. The instruction subtree is hash-consed, so `c` is
uploaded once and each of its tuples references the same e-class — the
duplication is in the tuple count, not in the instructions.

The reason is that this is a *search* index: a query for "this value reaches
that call" must match regardless of how many instructions sit in between, and
adjacency does not give that — a pattern over direct edges would have to be
written once per chain length.

Two properties make the closure safe to upload in place of the direct
relation:

- **Acyclicity survives.** The closure of a DAG is a DAG, so the post-order
  upload works unchanged.
- **Nothing is lost — but not because the closure is invertible.** It is
  *not*: the closure cannot tell a direct dependency from a reached-through
  one. In `a = f(); b = a + 1; c = a + b;` the direct relation
  `{B→A, C→A, C→B}` is already closed, and its transitive reduction is
  `{B→A, C→B}` — dropping `C→A` even though `c` really does read `a`. Two
  different direct relations can share one closure, so reduction recovers a
  minimal *generator*, not the original relation. Do not appeal to
  transitive-reduction uniqueness here (it is a real property of finite DAGs,
  Aho–Garey–Ullman 1972, but it is the wrong tool).

  What keeps the encoding lossless is that **operands are named in the
  instruction, not carried by the edge**: an instruction's direct reads are
  its `Var(Slot)` leaves, recoverable from its own expression tree whatever
  the edge set looks like. The edges only resolve *which* instruction defines
  each name. So stage 3's loss stays confined to `Unsupported` and
  non-`CSubset` constructs.

The cost is vector length: the closure has O(n²) edges in the worst case, and
the `world` chaining below makes that the *typical* case for straight-line
code, because every call then depends on every prior call. Since each edge is
its own tuple, that is O(n²) elements in the body vector. Measure it before
assuming it is affordable; if it is not, the fallback is uploading the
reduction and paying for reachability at match time instead.

An instruction carries its own expression tree, with `Var(Slot)` leaves. The
backward reference to an operand's definition is therefore **by name**,
resolved by the binding structure; the only `AppliedId` edge in a tuple is
the forward one. That is what lets both directions coexist without a cycle,
and it is why ordinary arithmetic rules (`add(?a, 0) → ?a`) still match —
they match the tree *inside* the instruction, not the dependency edge.

**No SSA and no φ nodes.** Gated SSA was tried and rejected; φ nodes do not
sit well in an e-graph. What replaces them:

**Compound statements are atomic.** An `if` or a loop is one node, and one
def-site for every variable assigned anywhere inside it. So
`x = 3; if (c) { x = 5; } else { x = 9; }` yields a dependency on the `if`
as a whole. This is the load-bearing choice: because a compound is a single
def-site, **every use has at most one reaching definition by name**, which
is exactly the condition that makes φ unnecessary. The absence of φ is a
consequence of the granularity, not an accepted imprecision.

**No cross-iteration dependencies.** Instructions inside a loop body do not
depend on other iterations; a loop-carried read resolves to the definition
reaching the loop from outside. This is what keeps a loop body's sub-DAG
acyclic without a theta/region fixpoint.

**The analysis is purely syntactic.** The edges record which written name
reaches which read, and nothing more. Semantics live in the rewrite rules —
an internal set plus user-supplied ones. Stated plainly so no later rule
author reads the DAG as a dataflow guarantee: **the soundness burden sits
entirely on the rules.** A rule hoisting an instruction out of a loop cannot
be justified from the dependency structure, because the structure does not
model iteration.

**Conservative ordering for calls.** Every call reads and writes an implicit
*world* variable, so calls chain unconditionally: `print("a"); print("b")`
are connected even though they share no operand. Output order is observable
and must not be rewritten away. A compound containing a call writes `world`
too, which falls out of the write-set walk below.

### What the encoding needs

1. **Write-set summary per compound** — "which variables does this
   `if`/`while` assign, anywhere inside". A recursive walk.

   **`Unsupported` must be treated as writing every variable in scope.**
   Assignments hidden inside an unmodelled construct are invisible to the
   walk, and a missing edge is a *confidently wrong* graph rather than a
   loudly absent one — the same failure mode as the `unwrap_or_default()`
   numeric bug fixed in step 2, two stages down.

2. **Scope-aware reaching-def resolution** — a `last def of x` map
   maintained during the walk; entering a compound retargets every variable
   in its write-set to the compound's own node. This is the whole of the
   "SSA" that is needed: Braun et al. with the φ step deleted. Its output is
   the *direct* dependency relation.

3. **Transitive closure of that relation** — the step that produces the
   tuples actually uploaded, one per closure edge. A plain reachability
   computation over the DAG the previous step yields; because the body is
   already in post-order, one reverse sweep unioning each instruction's
   successors' closures suffices, no fixpoint needed. Testable with no
   e-graph, like the two walks above.

4. **Crate work in the vendored fork.** `LanguageChildren` for tuples is the
   `TODO` at `slotted-egraphs/src/lang.rs:210`; variadic children
   (`Vec<AppliedId>`) do not exist either. The tuple itself stays arity 2, so
   variadic is needed for the *body vector*, whose length is now O(closure)
   rather than O(statements) — not for a tuple's dependency component.

5. **`CSubset` growth** — the compound-statement nodes, the call node,
   `world`.

### Not needed — recorded so they do not get reintroduced

- **No CFG, no basic blocks, no dominator tree.** The CAst's tree structure
  survives and the edges layer on top, per scope. A tuple's instruction may
  itself contain a body, so the representation is simply recursive.
- **No three-address / ANF flattening.** At statement granularity the
  expression tree *is* the instruction, and its `Var` leaves are where the
  edges attach. Flattening would only obscure that.
- **No single-return pass and no dead-value policy.** The root is the body
  sequence, not the return, so multiple returns are fine and an unconsumed
  instruction still sits in the sequence rather than vanishing.

### Settled, previously open

- `cast::BinOp::Div` — `CSubset` has `Div`. No decision left.
- `i64` → `i32` narrowing — `CSubset::Num` is already `i64`. The trap is
  closed, not deferred. Do **not** reintroduce an `as` conversion here.

### Still open

- **Tuple field order** — `(instruction, dependency)` or the reverse.
  Deferred deliberately; nothing depends on it yet.
- **Whether rewriting preserves the closure.** The closure is computed once,
  at upload; nothing in the e-graph maintains it as an invariant. After a rule
  fires, the surviving tuple set need not be transitively closed, and may
  still name an instruction the rewrite eliminated. Either the internal rules
  are constrained to keep it closed, or the closure is treated as an
  upload-time index that rules must not reason over. Decide before writing the
  first rule that touches a dependency component.
- **Direct vs. transitive is not visible in a tuple alone.** `(c, b)` and
  `(c, a)` have the same shape, so a rule matching one tuple cannot tell an
  immediate dependency from a reached-through one. That is the intent for
  queries — a pattern matches at any distance — but a rule author expecting
  adjacency gets silent over-firing. The information is not gone: a dependency
  is direct iff the name it defines appears among the instruction's `Var(Slot)`
  leaves, so a rule *can* recover adjacency by also matching the tree. Whether
  that is left to each rule or given a marked direct edge is open.
- **Whether a dependency-free instruction still gets a tuple.** With one tuple
  per closure edge, the first instruction in a body has no edge at all.
  Needs either a unit/none dependency or a bare-instruction element in the
  vector; falls out of the `CSubset` design.
- **Provenance of an edge.** A compound is one node, so an edge points at a
  whole `if` and its span is a *range*, not a point. Decide how that surfaces
  in a search result before `abt.rs` is written.

**Evaluation byproduct:** counting `Unsupported` nodes plus stage-3 `Err`s
across a real corpus gives "we fully lower N% of functions" — a real
number for the thesis evaluation rather than a claim.

---

## Migration order

Sequenced so the build stays green at every step:

1. ~~Move `simplified_ast.rs` → `cast/mod.rs`; move the builder into
   `cast/lower.rs` unchanged; add `Span` to every node type; fix the two
   bugs listed above.~~ **Done** (commit `a0da458`). Nodes are
   `struct { kind, span }` with the variants in `StmtKind` / `ExprKind`,
   so matches never bind a span. `Identifier` deliberately has no span:
   it is a hash key, and a span would make two occurrences of the same
   variable compare unequal.
2. ~~Make lowering total: add `Unsupported` variants; replace
   `_ => Vec::new()` and `todo!("Unknown Expression")`.~~ **Done**, not
   yet committed. Pattern used throughout: a `-> Option<Kind>` helper
   where every `?` means "not modelled", plus a thin total wrapper
   turning `None` into `Unsupported`. `collect_unsupported()` in
   `cast/mod.rs` is the diagnostics walker. 10 tests, including
   `lowering_never_panics_on_awkward_input` as the standing guard on the
   totality contract.
3. Add `print.rs` + round-trip test — safety net before widening anything.
4. Widen stage-1 coverage one node kind at a time, checking field names
   against the vendored `node-types.json` at
   `~/.cargo/registry/src/.../tree-sitter-c-0.24.2/src/node-types.json`.

   **On demand, not up front** (decided 2026-08-18): the rest of the pipeline
   is mapped out first, and a node kind is widened when something concrete
   needs it.

   **`if` — done 2026-08-22**, because the stage-3 write-set walk is the next
   buildable piece and its whole subject is compound statements. Written
   against today's CAst the walk would only ever take the `Unsupported`
   branch, so its tests would have proved nothing.

   `StmtKind::If { condition, then_branch: Compound, else_branch:
   Option<Compound> }`. Branches are `Compound`, not `Box<Statement>`, so a
   braceless `if (c) return 1;` becomes a one-statement compound. That inserts
   braces the source did not write — a formatting difference, not a semantic
   one — and it buys a single shape for both forms, which is what the
   write-set walk and stage 3's atomic-compound granularity both want. The
   grammar-exact alternative needs `Box<Statement>` plus a block-as-statement
   variant, which is a second construct. `else if` needs no representation:
   it is an `if_statement` in the `else` position, so chains nest.

   **`while` — done 2026-08-26**, for the same reason as `if`: the write-set
   walk's interesting case is a loop, where a variable assigned inside the body
   is read by the condition on the next iteration, and stage 1 modelled no loop
   at all. `StmtKind::While { condition, body: Compound }`, reusing the `if`
   branch shape and the same `build_block` helper (renamed from `build_branch`,
   since a loop body is not a branch).

   *Superseded:* `for` (2026-11-11) and `do { ... } while (c);` (2026-11-11)
   were both modelled in stage 1 afterwards, as `StmtKind::For` and
   `StmtKind::DoWhile`. `do`-`while` runs its body before the first test, so it
   is not a `While`; how stage 2 lowers it is open, since `B; while (c) { B }`
   duplicates the body and any declaration in it.

   *Superseded 2026-11-11: `break` and `continue` are now `StmtKind::Break` and
   `StmtKind::Continue`, targetless, since `switch` is still unmodelled.*

   **`break` and `continue` remain `Unsupported`,** which means a modelled
   `while` routinely holds an unmodelled statement — reported, and unprintable,
   rather than mistranslated. Treating a `continue` as falling through to the
   next statement is precisely the silent mistranslation this stage exists to
   prevent, and modelling it properly needs a representation of non-local exit
   that nothing here has. For the write-set walk this is safe but blunt:
   `Unsupported` writes every variable in scope, so a loop with a `break` gets
   a maximally conservative write set.

   Three tests used `while (1) { }` as their stand-in for "an unmodelled
   statement" and now use `goto end;` instead — a node kind that will plausibly
   never be modelled, so it will not need swapping again.

   **Compound assignment — done 2026-08-27**, triggered by starting stage 2.
   Four of the six planned passes turned out to have nothing to operate on:
   `desugar_compound_assign`, `desugar_incdec` and `for_to_while` each rewrite a
   construct stage 1 lowers to `Unsupported`, which discards the operands. The
   "model, don't desugar" contract is what makes those passes possible, and it
   had not been honoured for any of the three. This closes the first.

   `StmtKind::CompoundAssign { op: AssignOp, lhs, rhs }`. **`AssignOp` is a
   separate enum from `BinOp`, not a reuse of it.** Only four of C's ten
   compound assignments have a `BinOp` to desugar into, so sharing the enum
   would make `CompoundAssign { op: BinOp::Lt, .. }` representable — and
   `print` would render it `a <= b;`, valid C with a different meaning. Four
   variants keep that state out of the type, and `AssignOp::to_binop` is then
   total, which is exactly what the desugaring pass needs.

   `%=`, `&=`, `|=`, `^=`, `<<=` and `>>=` stay `Unsupported`, matching `%` and
   the bitwise operators being absent from `BinOp`. `compound_assign_op` is its
   own table rather than "strip the `=` and reuse `get_operation`": stripping
   would silently admit whatever that table grows next, so adding `%` there
   would make `%=` lower to an `AssignOp` that does not exist.

   Also found, and **not** fixed here: `split_declarations` is dead. Stage 1's
   `process_declaration` already returns one `StmtKind` per declarator, so
   `int a, b = 2;` arrives at stage 2 as two `Statement`s and the pass is the
   identity *correctly* rather than vacuously. As an identity function it cannot
   guard the invariant either. It should come out of `PASSES`, with a stage-1
   test pinning one-`Statement`-per-declarator in its place —
   `nested_declarators_lower` covers three separate declarations, not one
   multi-declarator, so nothing currently does.

   **`++` / `--` as statements — done 2026-11-09**, the first widening after the
   treecparser integration, and the second of the three stage-2 blockers.
   `StmtKind::IncDec { op: IncDecOp, target }`, with `IncDecOp::{Inc, Dec}` and a
   total `to_binop`, mirroring `AssignOp`.

   **Statement position only.** `i++;` discards the value, so prefix and postfix
   are the same node and `++i;` prints back as `i++;`. In value position
   (`j = i++`, `a[i++]`) the two forms differ and the result is consumed, so those
   stay `Unsupported` — `desugar_incdec` could not rewrite them soundly anyway.
   A target stage 1 cannot model (`p->n++`) is one local `Unsupported` inside the
   `IncDec`, as with `CompoundAssign`.

   **Comparison operators — done 2026-08-22**, immediately after `if`, since
   `if (i < 10)` was otherwise a modelled `if` around an `Unsupported`
   condition. `BinOp` gains `Lt | Gt | Le | Ge | Eq | Ne` beside the four
   arithmetic ones. Arithmetic and comparison share the enum because C gives a
   comparison an `int` result, so the CAst's type-free model does not
   distinguish them, and distinct constructors keep `add(?a, 0) → ?a` from
   reaching an `Lt`.

   **`&&` and `||` are excluded by decision, not omission.** They
   short-circuit, so the right operand is evaluated only conditionally — control
   flow wearing an operator's clothes. Modelling `p != 0 && g(p)` as an ordinary
   `BinaryOp` would assert to stage 3 and to every rewrite rule that both
   operands are always evaluated, which is false and would license reordering
   them. They stay `Unsupported` until something models the conditionality.
   `%` and the bitwise operators are absent for the duller reason that nothing
   needs them.

   This renumbered the printer's precedence table — comparisons bind looser
   than arithmetic, and equality looser than relational — which is the kind of
   change that silently emits text re-parsing into a *different* tree. Guarded
   by `comparison_precedence_matches_c` plus round-trip entries, and the table
   was mutation-tested: inverting two levels fails two tests.

   Still open, and deliberately not done here: **`CSubset` has `Add`, `Sub`,
   `Mul`, `Div`, `Eq` and none of the other five comparisons.** Nothing
   consumes it yet, and widening it now would pre-empt a real question — whether
   the e-graph subset wants `<=` primitively or derives it by rule from `<`.
   That belongs with `abt.rs`, where the rewrite rules are.

   Also still open, from the `if` work: **a block as a statement.** A bare
   `{ ... }` inside a body is still `Unsupported`, so `flatten_blocks` has
   nothing to collapse yet. Needed before that pass, not before the write-set
   walk.

   **Non-integer literals need an explicit decision here.** As of step 2
   floats (`1.5`, `1e9`), char literals (`'x'`), and integers that
   overflow `i64` all lower to `Unsupported` — correctly, and with a test
   pinning it. What is *not* decided is whether widening "literals" means
   giving them real `ExprKind` variants or leaving them `Unsupported`
   permanently. Float const-folding in an e-graph is where the soundness
   question lives (rounding is not associative, `NaN != NaN` breaks the
   equality relation), so leaving floats unsupported is a defensible
   final answer — but it should be a decision, not an accident.

   Two more known gaps left open from step 2, both belonging here:

   - `TranslationUnit` holds only `Vec<Function>`, so top-level globals
     and typedefs are still dropped silently. This is the one place stage
     1 does not yet meet its no-silent-drops contract. Fix by making it
     `Vec<Item>` with an `Item::Unsupported`.
   - Unnamed parameters (`void f(int)`) make `deconstruct_declarator`
     return `None`, so the whole function is skipped rather than lowered
     with a wrong arity. Skipping is the safer wrong answer until
     parameters are modelled properly.
5. Add normalize passes one at a time, each with its own test.
6. Move slot binding into `abt.rs`; wire up `SpanTree`; hook spans into
   `CAnalysis`.
7. Build the stage-3 encoding, in this order: the write-set walk (with
   `Unsupported` conservative), then scope-aware reaching-defs, then the
   tuple `LanguageChildren` work in the vendored fork, then the upload
   itself. The first two are plain CAst analyses and testable without any
   e-graph.
