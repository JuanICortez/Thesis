# CST → CAst Pipeline — Design Record

What the pipeline is and why it is shaped this way. Dates, "done" markers, bug
histories and next steps live in [`CST_TO_CAST_STATUS.md`](CST_TO_CAST_STATUS.md);
this file should stay true after the work is finished.

The core idea: translating the CST into a Rust tree and deciding which C
constructs to keep are two concerns with different change-drivers, and coupling
them makes both harder to understand and test. The pipeline separates them into
three explicit stages.

---

## Module layout

```
src/cast/mod.rs        owned AST types
src/cast/print.rs      CAst → C source        (pretty-printer)
src/cast/dump.rs       CAst → indented tree   (debug + structural equality)
src/translate/         stage 1: CST → CAst
src/normalize/         stage 2: CAst → CAst  (one file per pass)
src/subset/            stage 3: normalized CAst → (RecExpr<CSubset>, SpanTree)
src/subset/lower/      stage 3 lowering: build, expr, stmt, unit
```

Every stage is a top-level module and `cast` is purely the tree the stages pass
between plus the two ways to render it — nothing in `cast` rewrites. `normalize`
is a directory with one file per pass, since it is the module that grows with
every construct desugared. "Lowering" names only stage 3, which is the lossy
step.

Loop normalization lives in stage 2. Slot binding lives in stage 3, since it is
the only e-graph-specific part.

---

## Stage 1 — `translate/` (CST → CAst)

**Contract:** total, never panics, never silently drops, performs *no*
semantic rewriting.

- Entry point: `lower_translation_unit(&Tree, &str) -> TranslationUnit`
  — no `Result`.
- Unmodeled constructs become `Unsupported { kind: String, span: Span }`
  variants on both `Statement` and `Expression`. A separate walker
  (`collect_unsupported`) collects them for diagnostics without polluting the
  main path.
- **Model, don't desugar.** Compound assignment stays `+=`, `for` stays `for`,
  multi-declarator `int a, b = 2;` becomes one `Statement` per declarator.
- **Every node carries a `Span`**, which is what populates `CAnalysis::Data`'s
  span set. `Identifier` deliberately has no span: it is a hash key, and a span
  would make two occurrences of the same variable compare unequal.
- Declarators are handled recursively: `pointer_declarator` wraps an inner
  declarator, so unwrap to `(name, pointer_depth)` rather than asserting the
  node is an identifier.
- Implementation pattern: a `-> Option<Kind>` helper where every `?` means "not
  modelled", plus a thin total wrapper turning `None` into `Unsupported`.
- `TranslationUnit` holds `Vec<Item>` (`ItemKind::Function | Unsupported`), so
  globals, typedefs and unnameable function definitions are reported, not
  dropped.
- Numeric literals parse by radix and suffix and return `None` (→ `Unsupported`)
  for floats and overflow. A silent `unwrap_or_default()` here once turned
  `0x1f` into `0`; a confidently wrong tree is worse than a loud gap.

**Tests:** snippet → AST; assert no `Unsupported` for in-scope constructs;
`lowering_never_panics_on_awkward_input` as the standing guard on totality;
round-trip `lower(parse(print(ast))) ≡ ast` in `tests/round_trip.rs`.

### Stage-1 modelling decisions

Widening is **on demand**: the rest of the pipeline is mapped first, and a node
kind is modelled when something concrete needs it.

- **`if`** — `StmtKind::If { condition, then_branch: Compound, else_branch:
  Option<Compound> }`. Branches are `Compound`, not `Box<Statement>`, so a
  braceless `if (c) return 1;` becomes a one-statement compound. That inserts
  braces the source did not write — formatting, not semantics — and buys one
  shape for both forms, which the write-set walk and stage 3's atomic-compound
  granularity both want. `else if` needs no representation: it is an
  `if_statement` in the `else` position, so chains nest. Grammar note:
  `alternative` is an `else_clause` *wrapper*.
- **Loops** — `While { condition, body }`, `For { init: Vec<Statement>,
  condition: Option<Expression>, step: Vec<Statement>, body }` (clauses are
  statement lists so `i++, j--` keeps its sequence; `None` means true), and
  `DoWhile { body, condition }` as its own node, not a reordered `While` — its
  body runs before the first test. A loop body is a block, not a branch, hence
  `build_block`.
- **`break` / `continue`** — unit variants with no target field. The nearest
  loop is the only possible target while `switch` is unmodelled (it swallows its
  own `break`s). Revisit the moment `switch` is modelled. An unmodelled
  `continue` would be a silent mistranslation if treated as fall-through.
- **Compound assignment** — `CompoundAssign { op: AssignOp, lhs, rhs }`.
  `AssignOp` is a **separate enum from `BinOp`**: only four of C's ten compound
  assignments have a `BinOp` to desugar into, so sharing the enum would make
  `CompoundAssign { op: BinOp::Lt }` representable, and `print` would render it
  `a <= b;` — valid C with a different meaning. `AssignOp::to_binop` is then
  total. `compound_assign_op` is its own table rather than "strip the `=`":
  stripping would silently admit whatever `get_operation` grows next. `%=`,
  `&=`, `|=`, `^=`, `<<=`, `>>=` stay `Unsupported`.
- **`++` / `--`** — statement position only: `IncDec { op: IncDecOp, target }`.
  `i++;` discards the value, so prefix and postfix are the same node. In value
  position (`j = i++`, `a[i++]`) the forms differ and the result is consumed, so
  those stay `Unsupported`.
- **Comparisons** — `BinOp` holds `Lt | Gt | Le | Ge | Eq | Ne` beside the
  arithmetic four. C gives a comparison an `int` result, so the type-free CAst
  does not distinguish them; distinct constructors keep `add(?a, 0) → ?a` from
  reaching an `Lt`. The printer's precedence table follows C (comparisons looser
  than arithmetic, equality looser than relational).
- **`&&` and `||` are excluded by decision, not omission.** They short-circuit,
  so the right operand is evaluated only conditionally — control flow wearing an
  operator's clothes. Modelling them as an ordinary `BinaryOp` would assert to
  stage 3 and every rewrite rule that both operands are always evaluated, which
  would license reordering `p != 0 && g(p)`. They stay `Unsupported` until
  something models the conditionality. `%` and the bitwise operators are absent
  only because nothing needs them.
- **Non-integer literals.** Floats (`1.5`, `1e9`), char literals (`'x'`) and
  `i64` overflow lower to `Unsupported`. Leaving floats unsupported is a
  defensible final answer: rounding is not associative and `NaN != NaN` breaks
  the equality relation, so float folding in an e-graph is a soundness question.
  It should be a decision, not an accident (see the status log's open items).
- **Types are not modelled** and numeric literals are never narrowed: stage 3's
  `CSubset::Num` is `i64`. Do not reintroduce an `as` conversion.

---

## Stage 2 — `normalize/` (CAst → CAst)

> **Retired 2026-12-21.** The passes below are now ast-grep rules that rewrite the C text before
> translation (`crates/csearch-core/src/source_rewrite/`, ADR 0003). `hoist_declarations` and
> `flatten_blocks` were dropped. This section stays as the record of why each rewrite is shaped as it is.

**Contract:** meaning-preserving *for search* — it may approximate rare cases,
since csearch is not a compiler — idempotent, never introduces `Unsupported`.
Each pass is a standalone `fn(TranslationUnit) -> TranslationUnit` that can be
tested and enabled independently. A `PASSES` table drives the contract tests
(idempotence, never-introduces-`Unsupported`), so adding a pass to the table
enrolls it automatically; `the_contract_tests_are_not_vacuous` lists the passes
that do real work and asserts each rewrites something in `CORPUS`.

Passes, in order:

1. `desugar_compound_assign` — `a += b` → `a = a + b`.
2. `desugar_incdec` — `i++` → `i = i + 1`. Shares `is_duplicable_lvalue` with
   pass 1; value-position increments never reach it.
3. `for_to_while` — `for(init; cond; step) body` → `init; while(cond) { body;
   step }`. A `continue` aimed at this loop (nested loops excluded) becomes
   `step; continue;`. A missing condition becomes `1`.
4. `do_while_to_while` — `do B while (c)` → `while (c) B`.
5. `hoist_declarations` — every local declared at the top of the function body,
   initializers left behind as assignments. Moving the initializer would run it
   early; that split is the whole reason the pass is sound.
6. `flatten_blocks` — collapse redundant nested compounds. Needs a bare `{ .. }`
   to be a statement, which stage 1 does not model.
7. `hoist_value_incdec` — `j = i++` → `j = i; i = i + 1;` and `j = ++i` →
   `i = i + 1; j = i;`. Value-position `++`/`--` lower to `Unsupported`, so they
   reach stage 3 as an `Err`. Open question: evaluation order when the same
   variable occurs twice in one expression.

A pass that rewrites a construct stage 1 lowers to `Unsupported` has nothing to
operate on, because `Unsupported` discards the operands. That is why "model,
don't desugar" is the stage-1 contract.

### `desugar_compound_assign`

The guard is `is_duplicable_lvalue`, which admits only `ExprKind::Variable`. The
trap is the *lvalue expression* having a side effect: C evaluates `E1` once in
`E1 op= E2`, and the desugaring evaluates it twice, so `arr[i++] += 1` would
increment `i` twice. Declining is sound; rewriting wrongly is not.

What the guard is *not* for: `a += g()` where `g` modifies `a` is already
unsequenced in C, and `a = a + g()` is unsequenced in exactly the same way. The
right-hand side is not the problem.

Grouping falls out of building a tree rather than splicing text: the whole of
`rhs` becomes one operand, so `a *= b + 1` builds `Mul(a, Add(b, 1))` and prints
`a = a * (b + 1)`. The printer parenthesizes by *tree shape*, not by arithmetic —
`a += b * 2 + 1` prints as `a = a + (b * 2 + 1)` even though `+` is associative,
because `a + b * 2 + 1` re-parses as a different tree.

### Soundness traps

- Passes 1 and 2 duplicate the LHS (see above); restrict both to side-effect-free
  lvalues and leave the rest as-is.
- Pass 3 breaks `continue` if done naively: in a real `for`, `continue` still
  runs the step, and the naive `while` translation skips it. Hence
  `step; continue;`. A goto/label alternative was rejected as unstructured and
  hostile to the DAG encoding.

**Tests:** before/after C snippets compared through the printer; plus the
idempotence property `normalize(normalize(x)) == normalize(x)`.

### Decision: meaning over soundness

**Premise.** csearch is not a compiler. A stage-2 pass only has to keep the
program's *meaning* as far as search is concerned. Under that rule, most of the
complexity in `normalize/` was clash avoidance and declining, not the desugaring,
and most of it goes.

1. **No renaming.** The CAst has no scopes, and stage 3 binds a body's value
   names with `MultiBind`, so naming is irrelevant once a body reaches the
   slotted e-graph. Renames only had to be *correct* (no capture, no clash), not
   *canonical* — so do not grow stage 2 into a canonical-naming pass.
   - Two sibling `for (int i …)` loops leave two `int i` declarations in one
     block. Stage 3's last-def-of-`x` map reads the second as a new def of `i`,
     so the dependency edges come out the same as with a rename.
   - **Cost:** an outer `i` shadowed by a loop's `int i` and read after the loop
     gains a false dependency on the loop — an extra wrong edge, not a missing
     real one.
   - **Side effect:** printed C may redeclare a variable and not compile.
     Tree-sitter does not check that, so the print round-trip property holds.
2. **Never decline on `Unsupported`.** A declined loop stays a `For` or `DoWhile`,
   which `CSubset` does not accept, so declining loses more than it protects.
   Rewriting anyway is wrong in exactly one case: a `continue` hidden in an
   unmodelled `switch` misses its copy of `step`.
3. **`do B while (c)` → `while (c) B`** *(an experiment, not a conviction)*.
   The `continue` trap and the capture trap both vanish because the condition
   stays outside the body, and the output has the shape a query written as a
   `while` has. **Cost:** the body no longer runs at least once — a change of
   meaning, though stage 3 does not model iteration. **Watch out:** revisit if a
   search misses or over-matches on a do-while idiom (e.g. `do { .. } while (0)`),
   and be ready to restore `while (1) { B; if (c == 0) break; }` from git history
   (`c96d0ec`).

**Kept on purpose:**

- `step; continue;` in `for_to_while`. Without it a terminating loop becomes an
  infinite one — a change of meaning.
- `for (;;)` → `while (1)`. Dropping the condition inverts the loop.
- `is_duplicable_lvalue`. One line, and every non-variable lvalue is still
  `Unsupported`.

Shared traversal lives in `normalize/walk.rs` (a mutable block visitor over
`If`/`While`/`DoWhile`/`For` bodies). `step_before_continue` and the write-set
walk keep their own traversals on purpose.

### Why stage 2 is not an e-graph

The alternative considered: load the CAst into an auxiliary e-graph, add the
desugarings as rewrite rules (`x++ ≡ x = x + 1`, `for ≡ init; while`), saturate,
and extract with a cost function weighted toward the target forms. Rejected:

1. **There is no choice to make.** Equality saturation pays for itself when
   rewrites compete and no application order is obviously best. Every stage-2
   rewrite is directed, total over its guard, and has exactly one target;
   weighted extraction would pick the desugared form every time, so the e-graph
   reduces to plain term rewriting plus the cost of saturation and extraction.
2. **Statements are not terms.** An e-graph represents pure terms. Putting a C
   statement list into one requires an encoding of sequencing, declarations and
   effects — the problem stage 3's DAG encoding solves, and that encoding is
   designed for the *normalized* subset. Doing it in stage 2 means a second,
   harder encoding of unnormalized C, built to run rewrites that have no
   alternatives.
3. **It breaks the stage-2 contract.** Each pass is separately testable,
   separately disableable, idempotent, and carries its own argument in its doc
   comment. A rule set under saturation is reasoned about as a whole, and the
   extraction cost function becomes one more component to argue correct.

(An earlier fourth reason — non-local guards such as per-function name counts —
mostly disappeared with the renaming removal; the argument rests on the three
above.)

**Where an e-graph does fit — stage 3, not an auxiliary one.** Equivalences that
*do* compete and have no obvious canonical form — `a > b ≡ b < a`, commutativity
and associativity, `c == 0 ≡ !c`, constant folding — belong in stage 3's rule
set, where rules already match the expression tree inside each instruction.
Since this is a search index, they need no extraction: query and target both
saturate and match on e-classes, which is strictly better than committing to one
weighted representative.

**Division of labour:** stage 2 is a deterministic pipeline that shrinks C into
the subset stage 3 accepts; stage 3 is where equivalent forms are explored.
Scope-sensitive moves such as `hoist_declarations` stay algorithmic — the kind of
rewrite an e-graph handles worst. Equivalences such as `(mul ?a 2)` → `(add ?a
?a)` and `x + 0 → x` are rewrite rules the user opts into, never stage-2 passes:
they are domain specific, so the user decides whether they apply.

---

## `print.rs` (CAst → C source)

`print(&TranslationUnit) -> String`, emitting valid, compilable C. It pays for
itself three ways:

1. Golden tests read as C instead of as `Debug` output.
2. Round-trip property: `lower(parse(print(ast))) ≡ ast` (up to spans) — catches
   whole classes of stage-1 bugs cheaply.
3. The normalized C can go directly into the dissertation as a figure showing
   what the reduction does.

`dump` omits spans, so `dump(a) == dump(b)` *is* the spans-ignoring structural
equality; no `PartialEq` derive is needed.

---

## Stage 3 — `subset/` (normalized CAst → e-graph)

**Contract:** fallible — the *only* lossy stage.

- Entry: `lower_function(&Function) -> Result<(RecExpr<CSubset>, SpanTree), UnsupportedError>`
- `Unsupported` nodes in the input → `Err` carrying kind + span.
- Constructs outside `CSubset` → `Err` likewise.
- Slot binding for params and locals lives here.
- `SpanTree` is built alongside the `RecExpr` so `CAnalysis`'s span set is
  populated.
- A translation unit is `Unit(PartialOrder)` over the lowered `Fn` nodes with
  **no edges**: a pattern matches any subset of functions in any order. A
  function that fails to lower is skipped and reported; `seen` counts every
  function definition (including one stage 1 cannot name), so "N% lowered" is
  `lowered / seen`.

### The encoding

A function body is a `Body(MultiBind<PartialOrder>)`: one e-class per
statement, ordered by the dependency edges between them, bound as a whole over
the body's value names. (An earlier design uploaded a vector of
`(instruction, forward dependency)` tuples, one per edge of the transitive
closure. It was superseded: the fork's `PartialOrder::new(elements, edges)`
computes the closure from the direct edges and rejects cycles.)

**Why a closure at all.** This is a *search* index: a query for "this value
reaches that call" must match regardless of how many instructions sit in
between, and adjacency does not give that. The closure is not invertible — it
cannot tell a direct dependency from a reached-through one (in `a = f(); b = a +
1; c = a + b;` the direct relation `{B→A, C→A, C→B}` is already closed, and its
transitive reduction drops `C→A` although `c` reads `a`). What keeps the encoding
lossless is that **operands are named in the instruction, not carried by the
edge**: an instruction's direct reads are its `Var(Slot)` leaves, recoverable
from its own expression tree whatever the edge set looks like. Stage 3's loss
stays confined to `Unsupported` and non-`CSubset` constructs.

An instruction carries its own expression tree with `Var(Slot)` leaves, so the
backward reference to an operand's definition is **by name**, resolved by the
binding structure. That is why ordinary arithmetic rules (`add(?a, 0) → ?a`)
still match: they match the tree *inside* the instruction, not the dependency
edge.

**No SSA and no φ nodes.** Gated SSA was tried and rejected; φ nodes do not sit
well in an e-graph. What replaces them:

- **Compound statements are atomic.** An `if` or a loop is one node, and one
  def-site for every variable assigned anywhere inside it. So `x = 3; if (c) { x
  = 5; } else { x = 9; }` yields a dependency on the `if` as a whole. Because a
  compound is a single def-site, **every use has at most one reaching definition
  by name**, which is exactly the condition that makes φ unnecessary. The absence
  of φ is a consequence of the granularity, not an accepted imprecision.
- **No cross-iteration dependencies.** Instructions inside a loop body do not
  depend on other iterations; a loop-carried read resolves to the definition
  reaching the loop from outside. This keeps a loop body's sub-DAG acyclic
  without a theta/region fixpoint.
- **The analysis is purely syntactic.** The edges record which written name
  reaches which read, and nothing more. Semantics live in the rewrite rules.
  **The soundness burden sits entirely on the rules**: a rule hoisting an
  instruction out of a loop cannot be justified from the dependency structure,
  because the structure does not model iteration.
- **Conservative ordering for calls.** Every effectful statement depends on the
  previous one, so `print("a"); print("b")` are connected though they share no
  operand. Output order is observable and must not be rewritten away. The chain
  is carried by the order's effect edges, not a `world` variable. **Known loss:**
  `g(x) + g(x)` hash-conses to a single `Call` class, so the graph says one
  evaluation where C does two — accepted under "meaning over soundness"; thread a
  `world` slot through calls if a search needs the distinction.

### Reaching-defs: the dependency relation

Plain CAst analysis (`subset/summary.rs`, `subset/deps.rs`), testable with no
e-graph. It produces the *direct* edges; the fork computes the closure.

**Edges mean any dependency**, not only read-after-write:

- **read-after-write** — a read depends on the last write of that name;
- **write-after-read** — a write depends on every read of the value it replaces;
- **write-after-write** — a write depends on the last write, but only when no
  read sits between the two (otherwise the two edges above already force it by
  transitivity);
- **effect** — every effectful statement depends on the previous one.

`x = 1; y = x; x = 2;` therefore gives exactly `(0,1)` and `(1,2)`. Without the
anti-dependence edge the matcher would accept the query `x = 2; y = x`.

**Summary per statement.** `reads`, `writes` (name sets, each with an
`everything` flag) and `effect: bool`.

- A compound's summary is the union over everything inside it. Its `reads` also
  include its `writes`, because a conditional write lets the old value flow
  through.
- `Unsupported` reads and writes every name declared so far and is an effect.
  Nothing it hides may be missed: a missing edge is a confidently wrong graph.
- Effects: any call, any `Return`, any `Unsupported`, and any compound holding
  one.
- `int x;` writes nothing and only declares `x`; `int x = e;` writes `x`.
- A non-variable assignment target (`*p`, `a[i]`) writes everything.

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
statement to itself. A name with no reaching def (a parameter, an uninitialized
local) gets no edge.

**Nesting.** Compounds are atomic in the outer order. Each `If` branch and each
loop body is also swept on its own, giving a tree of orders that mirrors the
nesting. There are no loop-carried edges.

**Non-goals.** The transitive closure (the fork computes it); SSA, φ, a CFG,
dominance; semantic reasoning about calls or aliasing; loop-carried dependencies.

**Approach choice.** (A) one forward sweep with last-def and readers maps —
chosen. (B) compare every pair and emit an edge on any conflict — rejected: it
emits redundant edges such as `(0,2)` in the example, trimming them cannot use
transitive reduction (lossy), and it is O(n²) before the closure runs.

### `CSubset` nodes

Each statement becomes one e-class; the body's `PartialOrder` elements are those
classes. Nodes live in `src/lang.rs`.

| CAst | Node |
|---|---|
| `+ - * /`, `==` | `Add`, `Sub`, `Mul`, `Div`, `Eq` |
| `<` `>` `<=` `>=` `!=` | `Lt`, `Gt`, `Le`, `Ge`, `Ne` — 1:1 with `BinOp`; equivalences such as `gt(a,b) ≡ lt(b,a)` are rules |
| `Assign`; `Declaration` with an initializer | `Assign(var, rhs)` — one node, so `int x = 1;` matches `x = 1;` |
| `Declaration` without one | `Declare(var)` |
| `ExprStmt` | no node — the expression's own class is the element |
| `Return` | `Return(e)`, `ReturnVoid` |
| `Break`, `Continue` | leaf nodes |
| `If` | `If(cond, then, else)`; an absent `else` is an empty body, so the arity is fixed |
| `While` | `While(cond, body)` |
| bodies | `Body(MultiBind<PartialOrder>)`. The function binds every name (parameters and locals at any depth); a nested body is the same variant with no slots |
| function | `Fn(Symbol, AppliedId)` over a `Body` |
| translation unit | `Unit(PartialOrder)` over `Fn` nodes, no edges |
| `Call` | `Call(Symbol, Vec<AppliedId>)` — callee name, then arguments |
| string literal | `Str(Symbol)` |

**Not in `CSubset`:** `Unsupported`, `For`, `DoWhile`, `CompoundAssign`, `IncDec`
(stage 3 returns `Err`, or normalization removed them); `Not`, `And`, `Or` (the
CAst has none). Names are bound flat to slots, so a parameter and an initialized
local lower alike. `CAnalysis` needs no change; its default arm covers new
variants.

### Not needed — recorded so they do not get reintroduced

- **No CFG, no basic blocks, no dominator tree.** The CAst's tree structure
  survives and the edges layer on top, per scope. An instruction may itself
  contain a body, so the representation is recursive.
- **No three-address / ANF flattening.** At statement granularity the expression
  tree *is* the instruction, and its `Var` leaves are where the edges attach.
- **No single-return pass and no dead-value policy.** The root is the body
  sequence, not the return, so multiple returns are fine and an unconsumed
  instruction still sits in the sequence rather than vanishing.

### Settled

- `cast::BinOp::Div` — `CSubset` has `Div`.
- `i64` → `i32` narrowing — `CSubset::Num` is `i64`. The trap is closed. Do
  **not** reintroduce an `as` conversion.

### Open design questions

- **Whether rewriting preserves the dependency order.** The order is computed
  once, at upload; nothing in the e-graph maintains it as an invariant. After a
  rule fires, the surviving order need not be transitively closed and may still
  name an instruction the rewrite eliminated. Either the internal rules are
  constrained to keep it closed, or the order is an upload-time index that rules
  must not reason over. Decide before writing the first rule that touches a
  dependency component.
- **Direct vs. transitive is not visible in an edge.** A pattern matches at any
  distance, which is the intent for queries, but a rule author expecting
  adjacency gets silent over-firing. A dependency is direct iff the name it
  defines appears among the instruction's `Var(Slot)` leaves, so a rule *can*
  recover adjacency by also matching the tree. Whether that is left to each rule
  or given a marked direct edge is open.
- **Provenance of an edge.** A compound is one node, so an edge points at a whole
  `if` and its span is a *range*, not a point. Decide how that surfaces in a
  search result.
- **Pointer stores.** A store through a pointer is not an effect, so it is not
  ordered against an unrelated call.
- **Ground vs schematic equivalence.** Ground equations (`1 + 1 = 2`, only from
  folding) differ from schematic ones (`x * 2 = x + x`, `x + 0 = x`). Proposed,
  undecided: the e-graph keeps schematic rules only, and `compile_pattern`
  evaluates a pattern's ground sub-expressions so `(add 1 1)` matches by
  constant value via `CAnalysis`'s `Option<i64>`. Also open: whether constant
  folding stays always-on or becomes a user-enabled rule, and which rule
  connected a span to the pattern (the fork's `explanations` feature).

**Evaluation byproduct:** counting `Unsupported` nodes plus stage-3 `Err`s across
a real corpus gives "we fully lower N% of functions" — a real number for the
thesis evaluation rather than a claim.
