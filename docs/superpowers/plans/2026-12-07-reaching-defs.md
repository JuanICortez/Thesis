# Reaching-Defs Dependency Analysis Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Compute, for each function body, the direct dependency edges between its statements (read-after-write, write-after-read, write-after-write, effect chain), as a tree of orders mirroring compound nesting.

**Architecture:** A per-statement `Summary` (reads, writes, effect) replaces the write-set walk. One forward sweep per body keeps `last_def`, `readers` and `last_effect` maps and emits edges. Compounds are atomic in the outer order; each `If` branch and loop body is swept on its own. Plain CAst analysis, no e-graph.

**Tech Stack:** Rust, crate `csearch-core`. Tests lower C source with `crate::translate::build_translation_unit`.

**Spec:** `crates/csearch-core/CST_TO_CAST_PLAN.md`, section "Reaching-defs: the dependency relation" (approved 2026-12-07).

## Global Constraints

- Run all commands from the repo root `/home/juan.cortez/Tesis/Thesis`; the package is `csearch-core`.
- Code analysis and searches use `ast-grep` (`ast-grep run -l rust -p '<pattern>' <path>`), not grep.
- Docstrings say only what the function does; comments are at most 2 lines and only for non-obvious code.
- Temporary files go in a `.tmp/` folder in the session's directory, never `/tmp`.
- Commit messages end with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.
- Not in scope: the transitive closure, SSA/φ/CFG, loop-carried edges, reasoning about calls or aliasing.

## Review Focus

- A function with an empty body yields an empty order and no children.
- `x = x + 1; x = x + 1;` yields the single edge `(0,1)`; no statement depends on itself.
- Two readers of one def are both ordered before the next write: `a = x; b = x; x = 0;` gives `(0,2)` and `(1,2)`.
- A redeclared name (`int x = 1; int x = 2;`) is the same name, since renaming was removed: it gives the write-after-write edge `(0,1)`.
- `Unsupported` as the first statement, with no name declared before it, gives no edges beyond the effect chain.

---

### Task 1: Per-statement summary

**Files:**
- Create: `crates/csearch-core/src/subset/summary.rs` (by `git mv` from `write_set.rs`, then rewrite)
- Modify: `crates/csearch-core/src/subset/mod.rs` (replace `pub mod write_set;` with `pub mod summary;`)

**Interfaces:**
- Consumes: `crate::cast::{Compound, Statement, StmtKind, Expression, ExprKind, Identifier}`.
- Produces:
  - `pub struct NameSet` with `pub fn contains(&self, name: &Identifier) -> bool` (true for any name when unbounded), `pub fn names(&self) -> impl Iterator<Item = &Identifier>`, `pub fn is_unbounded(&self) -> bool`, `pub fn is_empty(&self) -> bool`.
  - `pub struct Summary { pub reads: NameSet, pub writes: NameSet, pub effect: bool }`.
  - `pub fn of_statement(statement: &Statement) -> Summary` and `pub fn of_compound(compound: &Compound) -> Summary` (union over its statements).

Rules the summary must follow:
- Reads: declaration initializer, assignment right-hand side, `ExprStmt`, `Return` value, `If`/`While`/`DoWhile`/`For` conditions, and everything read inside nested bodies and `For` init/step. `CompoundAssign` and `IncDec` read their target as well as write it. A plain `Assign` does not read its target.
- Writes: as today in `write_set.rs` (initialized declaration, assignment target, `CompoundAssign`, `IncDec`; an uninitialized declaration writes nothing).
- `effect` is true for any call, any `Return`, any `Unsupported` statement or expression, and any compound holding one.
- `Unsupported` statement or expression makes both `reads` and `writes` unbounded. A non-variable assignment target (`*p`, `a[i]`) does the same.
- A compound (`If`, `While`, `DoWhile`, `For`) additionally reads every name it writes (names only; an unbounded write set makes the reads unbounded too). A simple statement never does.

- [ ] **Step 1: Move the file and port its tests**

Run: `git mv crates/csearch-core/src/subset/write_set.rs crates/csearch-core/src/subset/summary.rs`. In `subset/mod.rs` change the module name to `summary`. Keep every existing test, with `statement_set` returning a `Summary`: `named(&set)` becomes the names of `summary.writes`, `set.has_effects()` becomes `summary.effect`, `set.is_unbounded()` becomes `summary.writes.is_unbounded()`. Replace `a_compound_with_no_assignment_writes_nothing` with `a_compound_with_no_assignment_writes_nothing_but_a_return_is_an_effect` asserting `writes.is_empty()` and `effect`.

- [ ] **Step 2: Write the new failing tests**

Add, in `summary.rs`'s test module (helper names as in the existing tests):
- `a_simple_assignment_reads_its_right_side_not_its_target`: `y = x + 1;` → reads `{x}`, writes `{y}`.
- `a_compound_assignment_and_incdec_read_their_target`: `s += n;` → reads `{s, n}`; `n--;` → reads `{n}`.
- `a_compound_reads_what_it_may_write`: `if (c) { x = 5; }` → reads ⊇ `{c, x}`.
- `a_condition_and_a_for_header_are_read`: `for (i = 0; i < n; i++) { s = s + i; }` → reads ⊇ `{i, n, s}`.
- `a_return_is_an_effect`: top-level `return x;` → `effect`, reads `{x}`.
- `a_compound_holding_a_return_is_an_effect`: `if (c) { return x; }` → `effect`.
- `an_unsupported_statement_touches_everything`: `if (c) { goto end; }` → reads and writes unbounded, `effect`.
- `a_pointer_store_reads_and_writes_everything`: `if (c) { *p = 1; }` → both unbounded.

- [ ] **Step 3: Run the tests to verify the new ones fail**

Run: `cargo test -p csearch-core subset::summary`
Expected: build errors or FAIL until the types exist.

- [ ] **Step 4: Implement `NameSet`, `Summary`, `of_statement`, `of_compound`**

Reshape the existing walk: it records into one struct, so make it record into `Summary`. Keep `record_target` and `record_declaration`, extended to the read side as listed above. Apply the "compound reads what it writes" rule once, after walking a compound statement's children.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p csearch-core`
Expected: all pass (the previous 130 library tests, with the ported and new `summary` ones in place of the `write_set` ones).

- [ ] **Step 6: Commit**

```bash
git add crates/csearch-core/src/subset
git commit -m "Replaced the write-set walk with a read/write/effect summary"
```

---

### Task 2: The sweep over one body

**Files:**
- Create: `crates/csearch-core/src/subset/deps.rs`
- Modify: `crates/csearch-core/src/subset/mod.rs` (add `pub mod deps;`)

**Interfaces:**
- Consumes: `summary::{of_statement, Summary, NameSet}`.
- Produces:
  - `pub struct Order { pub len: usize, pub edges: BTreeSet<(usize, usize)> }`, deriving `Debug, Clone, Default, PartialEq, Eq`. An edge `(i, j)` means statement `j` depends on statement `i`, always with `i < j`.
  - `fn order_of(statements: &[Statement], declared: &HashSet<Identifier>) -> Order` (private to `deps.rs`).

Behavior of `order_of`, per statement `j` in order (spec's sweep):
1. Take `Summary` of `j`. A name set that is unbounded stands for `declared` plus every name currently tracked in `last_def` or `readers`.
2. For each read name with a `last_def`: edge `(last_def, j)`.
3. For each write name: an edge `(r, j)` from every reader `r` of the current def; if there are no readers and a `last_def` exists, the edge `(last_def, j)`.
4. If `effect` and a `last_effect` exists: edge `(last_effect, j)`.
5. Then record: `j` joins `readers[name]` for each name it reads; for each name it writes, `last_def[name] = j` and `readers[name]` is cleared; if `effect`, `last_effect = j`.

A `Declaration` statement also adds its name to the sweep's own copy of `declared`, so a later `Unsupported` touches it. Never emit `(j, j)`.

- [ ] **Step 1: Write the failing tests**

In `deps.rs`'s test module, with a helper `edges(src: &str) -> Vec<(usize, usize)>` that lowers `src`, takes the first function, builds `declared` from its params and calls `order_of(&function.body.statements, &declared)`, returning the sorted edges:
- `raw_and_war_without_a_redundant_waw`: `int f(int x, int y) { x = 1; y = x; x = 2; return y; }` → `[(0,1), (1,2), (1,3)]`. (`return y` reads `y` from statement 1.)
- `waw_when_no_read_sits_between`: `int f(int x) { x = 1; x = 2; return 0; }` → `[(0,1)]`.
- `a_read_with_no_def_gives_no_edge`: `int f(int x) { return x; }` → `[]`.
- `two_calls_are_ordered`: `int f(int a) { g(a); h(a); return 0; }` → `[(0,1), (1,2)]`.
- `an_unrelated_write_is_not_ordered_against_a_call`: `int f(int a, int b) { g(a); b = 1; return b; }` → `[(0,2), (1,2)]` (the call and the `return` are both effects; `return b` reads `b`; there is no `(0,1)`).
- `a_compound_depends_on_the_earlier_def_of_what_it_may_write`: `int f(int c) { int x = 3; if (c) { x = 5; } return x; }` → `[(0,1), (1,2)]`.
- `unsupported_is_ordered_against_everything_declared`: `int f(int a) { int x = 1; goto end; x = 2; return 0; }` → `[(0,1), (1,2), (1,3)]` (the `goto` touches `x` and is an effect that the `return` follows).
- `a_return_is_ordered_after_a_call`: `int f(int a) { g(a); return a; }` → `[(0,1)]`.
- Review Focus tests: `an_empty_body_has_no_edges` (`int f(void) { }` → `[]`); `a_statement_never_depends_on_itself` (`int f(int x) { x = x + 1; x = x + 1; return 0; }` → contains `(0,1)`, and no `(i,i)`); `two_readers_both_precede_the_next_write` (`int f(int x, int a, int b) { a = x; b = x; x = 0; return 0; }` → contains `(0,2)` and `(1,2)`); `a_redeclared_name_is_the_same_name` (`int f(void) { int x = 1; int x = 2; return 0; }` → contains `(0,1)`); `unsupported_first_with_nothing_declared` (`int f(void) { goto end; g(); return 0; }` → `[(0,1), (1,2)]`, only the effect chain).

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p csearch-core subset::deps`
Expected: FAIL (no `order_of`).

- [ ] **Step 3: Implement `Order` and `order_of`**

Use `HashMap<Identifier, usize>` for `last_def`, `HashMap<Identifier, Vec<usize>>` for `readers`, `Option<usize>` for `last_effect`, and a `BTreeSet` so output is sorted and deduplicated. Expand an unbounded name set by iterating the union of `declared` and the keys of the two maps.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p csearch-core subset::deps`
Expected: PASS. Fix any expected edge list that disagrees with the spec's rules by re-deriving it from the sweep steps above, not by adjusting the code.

- [ ] **Step 5: Commit**

```bash
git add crates/csearch-core/src/subset
git commit -m "Added the reaching-defs sweep over one body"
```

---

### Task 3: Nesting and the public entry point

**Files:**
- Modify: `crates/csearch-core/src/subset/deps.rs`
- Modify: `crates/csearch-core/CST_TO_CAST_PLAN.md` (status of "What the encoding needs" items 1–2)

**Interfaces:**
- Consumes: `Order`, `order_of` from Task 2.
- Produces:
  - `pub struct Dependencies { pub order: Order, pub children: Vec<Vec<Dependencies>> }`, deriving `Debug, Clone, PartialEq, Eq`. `children[i]` holds the analyses of statement `i`'s bodies, in order: an `If`'s then-branch and, if present, else-branch; a `While`/`DoWhile`/`For`'s body; empty for any other statement. `children.len() == order.len`.
  - `pub fn dependencies_of(function: &Function) -> Dependencies`.

Child bodies are swept with `declared` = the function's params, plus every name declared by an enclosing body before the compound. A `For`'s `init` and `step` get no order of their own.

- [ ] **Step 1: Write the failing tests**

- `children_mirror_the_nesting`: `int f(int c) { if (c) { c = 1; } else { c = 2; } while (c) { c = c - 1; } return c; }` → `children.len() == 3`; `children[0].len() == 2`, `children[1].len() == 1`, `children[2].len() == 0`.
- `a_body_read_with_no_earlier_body_write_has_no_inner_edge`: `int f(int n, int s) { while (n) { s = s + n; } return s; }` → the loop's child order has no edges; the outer order has `(0,1)`.
- `inner_edges_use_the_bodys_own_indices`: `int f(int x, int y, int c) { if (c) { x = 1; y = x; x = 2; } return y; }` → the child order's edges are `[(0,1), (1,2)]`.
- `declared_names_reach_a_nested_unsupported`: `int f(int c) { int x = 1; if (c) { goto end; x = 2; } return x; }` → the child order's edges are `[(0,1)]`: the `Unsupported` touches `x`, declared in the enclosing body, so `x = 2` follows it. This fails if `declared` is not passed down.
- `an_empty_function_has_an_empty_tree`: `int f(void) { }` → `order.len == 0`, `children` empty.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p csearch-core subset::deps`
Expected: FAIL (no `Dependencies`).

- [ ] **Step 3: Implement `Dependencies` and `dependencies_of`**

One recursive function builds both the order and the children, keeping its own growing copy of `declared` as it passes `Declaration` statements. It should call `order_of` for the flat part so Task 2's tests keep covering it.

- [ ] **Step 4: Run the whole suite**

Run: `cargo test -p csearch-core`
Expected: all pass.

- [ ] **Step 5: Update the plan doc**

In `CST_TO_CAST_PLAN.md`, mark items 1 and 2 of "What the encoding needs" as done 2026-12-07 with a one-line pointer to `subset/summary.rs` and `subset/deps.rs`, and note that item 3 (the closure) is next. Update the section header "approved" to "implemented 2026-12-07".

- [ ] **Step 6: Commit**

```bash
git add crates/csearch-core
git commit -m "Added nested dependency orders and the dependencies_of entry point"
```
