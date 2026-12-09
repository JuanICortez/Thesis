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
src/subset/            stage 3: normalized CAst → (RecExpr<CSubset>, SpanTree)
```

**Revised 2026-08-15.** Stages 1 and 2 were originally planned as
`src/cast/lower.rs` and `src/cast/normalize.rs`, which left stage 3 as the only
top-level stage. They now sit beside `subset/`, so every stage is a top-level
module and `cast` is purely the tree the stages pass between plus the two ways
to render it — nothing in `cast` rewrites. `normalize` is a directory with one
file per pass, since it is the module that will grow with every construct
desugared.

`subset/` already had the right intent ("CAst → RecExpr lowering") — this
makes the layer it lowers *from* explicit. Loop normalization moves out of
`subset/` into stage 2; slot binding stays in `subset/` since it is the only
e-graph-specific part.

**Renamed 2026-12-09.** Stage 3 was `abt.rs`, then `src/abt/`, and is now
`src/subset/` (it no longer holds an ABT). Its lowering is split into
`subset/lower/{build,expr,stmt,unit}.rs`. Paths below were updated to match;
the dated plans under `docs/` were too.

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
7. `hoist_value_incdec` — `j = i++` → `j = i; i = i + 1;` and `j = ++i` →
   `i = i + 1; j = i;`. *Recorded 2026-12-05, not written.* Value-position `++`
   and `--` lower to `Unsupported` today, so they reach stage 3 as an `Err`
   (and the write-set walk treats them as writing everything). Needs the
   statement-position `IncDec` to exist, which it does; the open question is
   evaluation order when the same variable occurs twice in one expression.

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

### Why stage 2 is not an e-graph — recorded 2026-11-25

The alternative considered: load the CAst into an auxiliary e-graph, add the
desugarings as rewrite rules (`x++ ≡ x = x + 1`, `for ≡ init; while`), saturate,
and extract with a cost function weighted toward the target forms. Rejected,
for four reasons.

1. **There is no choice to make.** Equality saturation pays for itself when
   rewrites compete and no application order is obviously best (the
   phase-ordering problem). Every stage-2 rewrite is directed, total over its
   guard, and has exactly one target. Weighted extraction would pick the
   desugared form every time, so the e-graph reduces to plain term rewriting
   with the cost of saturation and extraction added.

2. **The guards are not local.** E-graph rules are pattern → pattern; the
   stage-2 side conditions read the whole function or a scope:
   - `for_to_while` rewrites only the `continue`s that target *this* loop,
     not a nested one; picks fresh names from per-function counts; and declines
     when an `Unsupported` occurs anywhere in the function.
   - `do_while_to_while` renames a declaration over its scope only — the
     declaration and the statements after it in its block.
   - `desugar_compound_assign`/`desugar_incdec` are the only local guards
     (`is_duplicable_lvalue`), and they are also the most trivial rewrites.

   Each non-local guard would become an e-class analysis or a check that
   reaches outside the e-graph, both harder to argue sound than the
   tree walk they replace.

3. **Statements are not terms.** An e-graph represents pure terms. Putting a
   C statement list into one requires an encoding of sequencing, declarations
   and effects — which is the problem stage 3's DAG encoding solves, and that
   encoding is designed for the *normalized* subset. Doing it in stage 2
   means a second, harder encoding of unnormalized C, built only to run
   rewrites that have no alternatives.

4. **It breaks the stage-2 contract.** Each pass is separately testable,
   separately disableable, idempotent, and carries its own soundness argument
   in its doc comment. A rule set under saturation is reasoned about as a
   whole, and the extraction cost function becomes one more component whose
   output has to be argued correct.

**Where an e-graph does fit — stage 3, not an auxiliary one.** Equivalences
that *do* compete and have no obvious canonical form — `a > b ≡ b < a`,
commutativity and associativity, `c == 0 ≡ !c`, constant folding — belong in
stage 3's rule set, where rules already match the expression tree inside each
instruction. Since this is a search index, they need no extraction at all:
query and target both saturate and match on e-classes, which is strictly better
than committing to one weighted representative.

**Corollary for renaming.** Stage 3 binds the body's value names with
`MultiBind`, so naming is irrelevant once a body reaches the slotted e-graph.
The renames in `for_to_while` and `do_while_to_while` exist only because the
CAst has no scopes; they must be *correct* (no capture, no clash), not
*canonical*. Do not grow stage 2 into a canonical-naming pass.

**Division of labour:** stage 2 is a deterministic pipeline that shrinks C into
the subset stage 3 accepts; stage 3 is where equivalent forms are explored.
Scope-sensitive moves such as `hoist_declarations` stay algorithmic — they are
the kind of rewrite an e-graph handles worst.

### Decision: meaning over soundness — drafted 2026-12-05, accepted 2026-12-07

**Premise.** csearch is not a compiler. A stage-2 pass only has to keep the
program's *meaning* as far as search is concerned, not be sound in the
compiler sense. Under that rule, most of the complexity in `normalize/` is not
the desugaring itself but clash avoidance and declining, and most of it can go.

**Decided 2026-12-07: items 1, 2 and 3 accepted, and the visitor cleanup is to
follow the removals. All of it is implemented. `step_before_continue` and the write-set walk keep their own traversals on purpose.** Item 3 is accepted as
an experiment, not a conviction (see its watch-out).

#### 1. Remove renaming entirely — done 2026-12-07

The "Corollary for renaming" above already says the renames exist only because
the CAst has no scopes, and that `MultiBind` makes names irrelevant in stage 3.
Without them:

- Two sibling `for (int i …)` loops leave two `int i` declarations in one
  block. Stage 3's last-def-of-`x` map reads the second as a new def of `i`,
  so the dependency edges come out the same as with the rename.
- **Cost:** an outer `i` shadowed by a loop's `int i` and read after the loop
  gains a false dependency on the loop. Rare, and an extra wrong edge rather
  than a missing real one.
- **Side effect:** printed C may redeclare a variable and so not compile.
  Tree-sitter does not check that, so the print round-trip property still
  holds.

Removes:

- `rename.rs` (~390 lines with tests).
- `for_to_while.rs`: `Names`, `declared_names`, `count_in_compound`, the
  rename loop in `prepare`, and the rename tests.
- `do_while_to_while.rs`: `avoid_capture`, `holds_continue`, `variables_in`,
  and the capture tests (moot anyway if item 3 is accepted).
- `hoist_declarations` trap 1 (collisions) disappears: the pass becomes "move
  each declaration to the top, leave an assignment behind". The shadowing guard
  in `flatten_blocks` disappears with it.

#### 2. Stop declining on `Unsupported` — done 2026-12-07

`for_to_while` rules 1–2 and `do_while_to_while` rules 1–2 decline a loop whose
body or clauses hold an `Unsupported` node. A declined loop stays a `For` or
`DoWhile`, which `CSubset` does not accept, so declining loses more than it
protects. Rewriting anyway is wrong in exactly one case: a `continue` hidden in
an unmodelled `switch` misses its copy of `step` (or of the exit test).

#### 3. `do B while (c)` → `while (c) B` — done 2026-12-07, an experiment

**Watch out:** the user is not fully convinced. It changes meaning (the body no
longer runs at least once), and a query that hinges on a body executing before
its first test will not distinguish `do` from `while`. Revisit if a search misses
or over-matches on a do-while idiom (e.g. `do { .. } while (0)`), and be ready
to restore the `while (1) { B; if (c == 0) break; }` form from git history
(`c96d0ec`).


- **Gain:** the `continue` trap and the capture trap both vanish, because the
  condition stays outside the body. The pass shrinks to ~15 lines. The output
  also has the shape a query written as a `while` has; today's
  `while (1) { B; if (c == 0) break; }` hides the condition inside an `if`.
- **Cost:** loses "the body runs at least once". Stage 3 does not model
  iteration, so that is the only distinction lost — but it *is* a change of
  meaning, which is why this one is not marked recommended.

#### Keep as they are

- **`step; continue;` in `for_to_while`.** ~20 lines; without it a
  terminating loop becomes an infinite one, which is a change of meaning.
- **`for (;;)` → `while (1)`.** Dropping the condition inverts the loop.
- **`is_duplicable_lvalue`** in `desugar_compound_assign`/`desugar_incdec`.
  One line, and every non-variable lvalue is still `Unsupported` today.

#### Orthogonal cleanup — done 2026-12-07 (`normalize/walk.rs`)

About seven functions hand-roll the same recursion over `If`/`While`/
`DoWhile`/`For` bodies (`rewrite_nested`, `holds_unsupported`,
`count_in_compound`, `step_before_continue`, `exit_before_continue`, both
`desugar_in_statement`s). One shared mutable block visitor would remove most of
it. Independent of the soundness question, but worth more once renaming is
gone.

#### If accepted, also update

- `normalize/mod.rs` contract 1: "semantics-preserving" → "meaning-preserving
  for search; may approximate rare cases". Pass doc comments lose their
  "soundness trap" sections for the traps that no longer apply.
- The "Corollary for renaming" and "Why stage 2 is not an e-graph" point 2,
  whose non-local guards mostly disappear (that argument would rest on points
  1, 3 and 4 alone).

**Rough size effect:** `for_to_while.rs` ~580 → ~250 lines,
`do_while_to_while.rs` ~485 → under 100 (with item 3), `rename.rs` deleted.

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

## Stage 3 — `subset/` (normalized CAst → e-graph)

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

**Conservative ordering for calls.** *(2026-12-07: carried by the order's effect
edges, not a `world` variable — see "CSubset growth" below.)* Every call reads and writes an implicit
*world* variable, so calls chain unconditionally: `print("a"); print("b")`
are connected even though they share no operand. Output order is observable
and must not be rewritten away. A compound containing a call writes `world`
too, which falls out of the write-set walk below.

### Reaching-defs: the dependency relation — implemented 2026-12-07

**Intent.** Stage 3 binds a body as a `PartialOrder` whose edges are the
dependencies between its instructions. This analysis produces the *direct*
edges. The transitive closure is a separate step on top of it. Plain CAst
analysis, testable with no e-graph.

**Edges mean any dependency**, not only read-after-write (decided by Juan,
2026-12-07):

- **read-after-write** — a read depends on the last write of that name;
- **write-after-read** — a write depends on every read of the value it replaces;
- **write-after-write** — a write depends on the last write, but only when no
  read sits between the two (otherwise the two edges above already force it by
  transitivity). The 2026-12-05 note had this backwards;
- **effect** — every effectful statement depends on the previous one.

`x = 1; y = x; x = 2;` therefore gives exactly `(0,1)` and `(1,2)`.

**Summary per statement.** `reads`, `writes` (name sets, each with an
`everything` flag) and `effect: bool`. It replaces the write-set walk: the
existing `subset/write_set.rs` becomes this summary and its tests move with it.

- A compound's summary is the union over everything inside it. Its `reads` also
  include its `writes`, because a conditional write lets the old value flow
  through, so the compound depends on the earlier def of anything it may write.
- `Unsupported` reads and writes every name declared so far (parameters and
  declarations before it), and is an effect. Nothing it hides may be missed:
  a missing edge is a confidently wrong graph.
- Effects: any call, any `Return`, any `Unsupported`, and any compound holding
  one. This is the conservative call ordering, by Juan's decision.
- `int x;` writes nothing and only declares `x`; `int x = e;` writes `x`.
- A non-variable assignment target (`*p`, `a[i]`) writes everything, as before.

**The sweep.** One forward pass per body, keeping `last_def[name]`,
`readers[name]` (readers since that def) and `last_effect`. For statement `j`:

1. each name in `reads`: edge `last_def → j`, if one exists;
2. each name in `writes`: an edge from every reader of the current def to `j`,
   or, if there are none, from `last_def`;
3. if `effect`: edge `last_effect → j`;
4. then record: `j` joins `readers` for what it reads; for what it writes it
   becomes `last_def` and `readers` is cleared; if `effect`, it becomes
   `last_effect`.

Edges are deduplicated, run forward only (so acyclic), and never join a
statement to itself. A name with no reaching def (a parameter, an
uninitialized local) gets no edge.

**Nesting.** Compounds are atomic in the outer order. Each `If` branch and each
loop body is also swept on its own, giving a tree of orders that mirrors the
nesting. There are no loop-carried edges: a read inside a body that no earlier
body statement writes has no edge in that body's order. The enclosing order
already links the whole loop to the def reaching it.

**Goals.** Direct edges that match the examples above; `Unsupported` handled
conservatively; deterministic output; O(n) per body.

**Non-goals.** The transitive closure (the fork's `PartialOrder` computes it); SSA, φ, a CFG, dominance;
semantic reasoning about calls or aliasing; loop-carried dependencies.

**Approaches.** (A) one forward sweep with last-def and readers maps — chosen.
(B) compare every pair of statements and emit an edge on any conflict —
rejected: it emits redundant edges such as `(0,2)` in the example, trimming
them cannot use transitive reduction (lossy, see above), and it is O(n²)
before the closure even runs.

**Left to the builder.** Type names and module layout (`subset/summary.rs` and
`subset/deps.rs` are suggestions); the exact shape of the nested tree of orders;
whether a `for`'s `init` and `step` get orders of their own, or are summarized
only. After `for_to_while` no `For` reaches stage 3, so the second is fine.

**Tests.** The `x = 1; y = x; x = 2;` example; WAW with and without a reader
between; two calls ordered and an unrelated write left unordered from them; a
compound depending on the earlier def of a variable it may write
(`x = 3; if (c) { x = 5; }`); `Unsupported` ordered against everything declared;
a parameter read giving no edge; a `Return` ordered after a call; a loop body
read resolving to no inner edge; all edges forward, no duplicates, no
self-edges.

### CSubset growth — design 2026-12-07, approved; implemented 2026-12-08

Implemented in `src/lang.rs` (the nodes, plus `Fn(Symbol, AppliedId)` wrapping a
function's name and its `Body`, added 2026-12-08) and `src/subset/lower/`
(`lower_function`: names bound flat to slots, one node per statement, each body's
edges taken from `dependencies_of`). The translation unit is `Unit(PartialOrder)`
over the lowered `Fn` nodes with no edges (`src/subset/lower/unit.rs`, `lower_translation_unit`,
2026-12-08); a function that fails to lower is skipped and listed in
`LoweredUnit::skipped`. `seen` counts every function definition, including one stage 1
cannot name (an `Unsupported` item of kind `FuncDef`), so "N% lowered" is
`lowered / seen`. Stage 1 does not model string
constants, so `Str` is unreachable from C source until it does.

**Intent.** `CSubset` today holds only expressions (`Var`, `Num`, `Add`, `Sub`,
`Mul`, `Div`, `Eq`). Lowering a normalized body needs a node for every
construct that reaches stage 3. Each statement becomes one e-class, and the body's
`PartialOrder` elements are those classes.

**New nodes** (all decided with Juan, 2026-12-07):

| CAst | Node |
|---|---|
| `<` `>` `<=` `>=` `!=` | `Lt`, `Gt`, `Le`, `Ge`, `Ne` — 1:1 with `BinOp`; equivalences such as `gt(a,b) ≡ lt(b,a)` are stage-3 rules |
| `Assign`; `Declaration` with an initializer | `Assign(var, rhs)` — one node, so `int x = 1;` matches `x = 1;` |
| `Declaration` without one | `Declare(var)` |
| `ExprStmt` | no node — the expression's own class is the element |
| `Return` | `Return(e)`, `ReturnVoid` |
| `Break`, `Continue` | leaf nodes |
| `If` | `If(cond, then, else)`; an absent `else` is an empty body, so the arity is fixed |
| `While` | `While(cond, body)` |
| bodies | `Body(MultiBind<PartialOrder>)`. The function binds every name (parameters and locals at any depth); a nested body is the same variant with no slots |
| `Call` | `Call(Symbol, Vec<AppliedId>)` — callee name, then the argument list (the fork's `LanguageChildren` covers `Symbol` and `Vec<AppliedId>`; it does *not* cover `String`) |
| string literal | `Str(Symbol)` |

**Not added.** `Unsupported`, `For`, `DoWhile`, `CompoundAssign` and `IncDec`
(stage 3 returns `Err`, or normalization removed them); `Not`, `And`, `Or` (the
CAst has none).

**`world` is dropped** (decided 2026-12-07). The effect chain is carried by the
order's edges, so a `world` slot would only add an operand to every `Call`.
**Known loss:** two calls in one expression, `g(x) + g(x)`, hash-cons to a
single `Call` class, so the graph says one evaluation where C does two. Accepted
under "meaning over soundness"; revisit if a search needs the distinction, and
thread a `world` slot through calls if so.

**Open, separate.** A store through a pointer is not an effect today (see the
reaching-defs rulings), so it is not ordered against an unrelated call.

**Left to the builder.** `define_language!` spellings and the exact binding of
each name to its slot; `CAnalysis` needs no change, its default arm covers the
new variants.

### What the encoding needs

1. **Write-set summary per compound** — *done 2026-12-07 as a read/write/effect
   summary, `subset/summary.rs`.* — "which variables does this
   `if`/`while` assign, anywhere inside". A recursive walk.

   **`Unsupported` must be treated as writing every variable in scope.**
   Assignments hidden inside an unmodelled construct are invisible to the
   walk, and a missing edge is a *confidently wrong* graph rather than a
   loudly absent one — the same failure mode as the `unwrap_or_default()`
   numeric bug fixed in step 2, two stages down.

2. **Scope-aware reaching-def resolution** — *done 2026-12-07, `subset/deps.rs`:
   direct edges of every kind, one order per body. Superseded by the section
   above.* — a `last def of x` map
   maintained during the walk; entering a compound retargets every variable
   in its write-set to the compound's own node. This is the whole of the
   "SSA" that is needed: Braun et al. with the φ step deleted. Its output is
   the *direct* dependency relation.

3. **Transitive closure of that relation** — *not needed, 2026-12-07:
   the fork's `PartialOrder::new(elements, edges)` computes it from the direct
   edges (and rejects cycles). Pass `Order.edges` in as they are.* Old text: the step that produces the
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

5. **`CSubset` growth** — see the design section above (no `world`).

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
  in a search result before `subset/` is written.
- **Anti-dependence edges — decided 2026-12-07: emitted.** The 2026-12-05
  deferral is superseded. In `x = 1; y = x; x = 2;` the order must hold
  `(0,1)` and `(1,2)`, or the matcher accepts the query `x = 2; y = x`. See
  "Reaching-defs: the dependency relation" above.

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
   That belongs with `subset/`, where the rewrite rules are.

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
6. Move slot binding into `subset/`; wire up `SpanTree`; hook spans into
   `CAnalysis`.
7. Build the stage-3 encoding, in this order: the write-set walk (with
   `Unsupported` conservative), then scope-aware reaching-defs, then the
   tuple `LanguageChildren` work in the vendored fork, then the upload
   itself. The first two are plain CAst analyses and testable without any
   e-graph.
