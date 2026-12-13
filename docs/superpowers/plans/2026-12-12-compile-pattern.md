# compile_pattern (steps A and B) Implementation Plan

> **Superseded 2026-12-12 (Juan):** `search_constant` and `CompiledPattern.constant` were removed; patterns match by structure only and a user wanting `2` to find `1 + 1` turns materialization on. Sections below that mention them describe the removed design. See ADR 0001.


> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let Python turn a valid C fragment into the S-expression patterns `search_expr` / `search_statements` take, and let a fully ground expression be searched by constant value.

**Architecture:** Two Rust functions wrap a fragment in a dummy function, run the existing translate, normalize and lower pipeline, then unwrap the result into printed items plus a slot-to-identifier mapping (and, for expressions, an evaluated constant). `CodeBase::search_constant` finds classes by analysis constant. Rust knows no surface syntax (`_`, `?a`, `...`); Python substitutes slots and marks `...`.

**Tech Stack:** Rust, the in-repo `slotted-egraphs` fork.

**Spec:** `docs/superpowers/specs/2026-12-12-compile-pattern-design.md` (with `docs/adr/0001-constants-are-known-not-materialized.md`).

## Global Constraints

- Rust must not parse or mention `_`, `?x` or `...`; the marker `__ellipsis` is just a call that lowers like any other.
- Wrappers, exactly: expression `int __pat() { return <fragment>; }`; statements `void __pat() { <fragment> }`.
- The shape guard (spec): the wrapped source must give exactly one function item that lowers, else a `PatternError`; never panic on any input.
- Statement items are the body's elements only, in order, with no order edges; compound statements (`If`, `While`, nested `Body` after normalization) are rejected with a `PatternError` that names the construct.
- `constant` uses `CAnalysis` semantics (checked `i64`, division by zero is `None`) and is evaluated only when the fragment uses no identifiers.
- `search_constant` respects `ensure_usable`, ignores the materialization flag, and returns every class with that constant (spans from `spans_of`).
- Code comments at most 2 lines; docstrings say what, not why. Code analysis with `ast-grep`. Temporary files in `.tmp/` of the session folder. Commit messages end with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`; commit explicit paths, not `git add -A` (the tree holds unrelated uncommitted docs).

## Review Focus

- A fragment that tries to escape the wrapper (`1; } int g() { return 2`) or defines `__pat`: pinned in Task 2.
- Invalid C and an `i64`-overflowing literal return `PatternError`, never a panic: pinned in Task 2.
- `binders` prints slots with the same text used inside `items`, one entry per identifier, even when an identifier repeats: pinned in Task 2.
- A statement fragment with `x++` or `+=` still yields one item per normalized statement and keeps the marker's position: pinned in Task 3.
- `search_constant` on a value no class holds returns an empty list, and works after a saturation abandoned as unsound (`Unusable`): pinned in Task 4.

---

### Task 1: Expose the name-to-slot table from lowering

**Files:**
- Modify: `crates/csearch-core/src/subset/lower/build.rs` (`Names`), `crates/csearch-core/src/subset/lower/stmt.rs` (`lower_function`), `crates/csearch-core/src/subset/lower/mod.rs` and `crates/csearch-core/src/subset/mod.rs` (re-exports)
- Test: `crates/csearch-core/src/subset/tests/` (a new `binders.rs` registered in `tests/mod.rs`)

**Interfaces:**
- Produces: `pub fn lower_function_named(function: &Function) -> Result<(Lowered, Vec<(Slot, Identifier)>), UnsupportedError>` re-exported from `crate::subset`. `lower_function` keeps its signature and calls it. The `Vec` lists every name the function used, in first-use order, each exactly once.

- [ ] **Step 1: Write the failing tests** in `binders.rs` (use the existing helpers in `subset/tests/mod.rs` to get a `Function` from C source, or build it with `build_translation_unit` and `normalize`):
  - `a_function_reports_each_name_once_in_first_use_order`: `int f(int a, int b) { return a + b + a; }` gives names `["a", "b"]`.
  - `a_name_used_only_in_the_body_is_reported`: `int f() { return x + y; }` (undeclared) gives `["x", "y"]`.
  - `the_reported_slots_are_the_ones_bound_by_the_body`: the slots returned equal the `slots` of the function's `Body` node.

- [ ] **Step 2: Run** `cargo test -p csearch-core binders` — Expected: compile failure (`lower_function_named` missing).

- [ ] **Step 3: Implement** `Names::binders(&self) -> Vec<(Slot, Identifier)>` (iterate `order`, look up the name in `slots`; keep a reverse list, since `slots` maps name to slot) and `lower_function_named` returning it next to the lowered function; `lower_function` calls it and drops the names.

- [ ] **Step 4: Run** `cargo test -p csearch-core` — Expected: all pass.

- [ ] **Step 5: Commit** `feat: expose the name-to-slot table of a lowered function`.

---

### Task 2: `compile_expr_pattern`

**Files:**
- Modify: `crates/csearch-core/src/pattern.rs` (currently a stub comment; make it `pattern/mod.rs` with `pattern/tests.rs` for the tests, matching the crate's test layout)
- Test: `crates/csearch-core/src/pattern/tests.rs`

**Interfaces:**
- Consumes: `lower_function_named` (Task 1); `build_translation_unit`, `normalize`, `CAnalysis::default()`.
- Produces, in `crate::pattern`:
  ```rust
  pub struct CompiledPattern { pub items: Vec<String>, pub binders: Vec<(String, String)>, pub constant: Option<i64> }
  pub enum PatternError { NotOneFunction, Unlowerable(String), WrongShape(String), Compound(String) }
  pub fn compile_expr_pattern(fragment: &str) -> Result<CompiledPattern, PatternError>;
  ```
  `binders` pairs are (printed slot, identifier). `PatternError` derives `Debug, Clone, PartialEq, Eq` and implements `Display`.

- [ ] **Step 1: Write the failing tests** (parse and compare printed text; slot numbers vary, so extract them from `binders`):
  - `two_distinct_identifiers_give_an_add_of_two_slots`: `__w0 + __w1` has one item that equals `format!("(add (var {s0}) (var {s1}))")` where `(s0, s1)` come from `binders` for `__w0`, `__w1`, and `s0 != s1`.
  - `a_repeated_identifier_gives_the_same_slot_twice`: `__w0 + __w0` gives `(add (var {s}) (var {s}))` and exactly one binder.
  - `a_ground_expression_stays_structural_and_has_a_constant`: `1 + 1` gives items `["(add 1 1)"]`, `constant == Some(2)`, no binders; `(1 + 1) * 3` gives `Some(6)`; `1 / 0` gives `None`.
  - `a_fragment_with_an_identifier_has_no_constant`: `__w0 + 1` gives `constant == None`.
  - `a_fragment_cannot_escape_the_wrapper`: `1; } int g() { return 2` returns `Err(_)`, as does a fragment that defines `__pat` (`1; } int __pat() { return 2`).
  - `invalid_c_is_an_error_not_a_panic`: `+ + (` and the empty string return `Err(_)`.
  - `an_overflowing_literal_is_an_error`: `99999999999999999999` returns `Err(PatternError::Unlowerable(_))` (if lowering instead yields `Ok` with a wrapped value, stop and report: that breaks the no-narrowing rule).

- [ ] **Step 2: Run** `cargo test -p csearch-core pattern` — Expected: compile failure.

- [ ] **Step 3: Implement** `compile_expr_pattern` in `pattern/mod.rs`: wrap, `normalize(build_translation_unit(src))`; require exactly one item and that it is `ItemKind::Function` (else `NotOneFunction`); `lower_function_named` (error to `Unlowerable` with the `UnsupportedError` text); take `Fn` then its `Body`; require the body has exactly one child and that its node is `Return` with one child (else `WrongShape`); print that child's `RecExpr` with `to_string()`. `binders` print each slot with `to_string()`. Constant: only when `binders` is empty, add the expression to a scratch `EGraph::<CSubset, CAnalysis>::new(CAnalysis::default())` and read `analysis_data(id.id).0`. Keep helpers private so Task 3 reuses the wrap-and-lower step.

- [ ] **Step 4: Run** `cargo test -p csearch-core` — Expected: all pass.

- [ ] **Step 5: Commit** `feat: compile a C expression fragment to a pattern`.

---

### Task 3: `compile_stmts_pattern`

**Files:**
- Modify: `crates/csearch-core/src/pattern/mod.rs`
- Test: `crates/csearch-core/src/pattern/tests.rs`

**Interfaces:**
- Consumes: Task 2's private wrap-and-lower helper, `CompiledPattern`, `PatternError`.
- Produces: `pub fn compile_stmts_pattern(fragment: &str) -> Result<CompiledPattern, PatternError>` returning one item per body element in order (no order edges), `constant: None`.

- [ ] **Step 1: Write the failing tests:**
  - `statements_come_back_in_order_with_the_marker`: `__a = __w0; __ellipsis(); return __a;` gives items `["(assign (var {a}) (var {w}))", "(call __ellipsis)", "(return (var {a}))"]` with slots read from `binders`, and no item contains `<`.
  - `compound_assignment_matches_its_expansion`: items for `__w0 += 1;` equal the items for `__w0 = __w0 + 1;` once each is compiled and its slot is substituted by a fixed token (replace the printed slot with `S`).
  - `a_postfix_increment_is_one_statement`: `__w0++;` gives exactly one item.
  - `adjacent_markers_are_two_items`: `__w0++; __ellipsis(); __ellipsis();` gives 3 items (Python collapses them).
  - `compound_statements_are_rejected`: for each of `if (__w0) { __w0 = 1; }`, `while (__w0) { __w0--; }`, `for (;;) { }` the result is `Err(PatternError::Compound(name))` where `name` is non-empty.
  - `a_statement_fragment_cannot_escape_the_wrapper`: `__w0 = 1; } int g() { return 2;` returns `Err(_)`.

- [ ] **Step 2: Run** `cargo test -p csearch-core pattern` — Expected: compile failure.

- [ ] **Step 3: Implement** `compile_stmts_pattern`: wrap as the void wrapper, reuse the helper, take the body's children as items; reject any element whose root node is `If`, `While` or `Body` with `Compound(<node name>)`.

- [ ] **Step 4: Run** `cargo test -p csearch-core` — Expected: all pass.

- [ ] **Step 5: Commit** `feat: compile a C statement fragment to pattern tokens`.

---

### Task 4: `CodeBase::search_constant`

**Files:**
- Modify: `crates/csearch-core/src/codebase/search.rs`
- Test: `crates/csearch-core/src/codebase/tests/expr_search.rs` (reuse `code_base`, `code_base_with`, `SUM_AND_TWO`, `span_of` from `tests/mod.rs`)

**Interfaces:**
- Produces: `pub fn search_constant(&self, value: i64) -> Result<Vec<Match>, SearchError>` on `CodeBase`; each `Match` has an empty `subst` and `spans: self.spans_of(..)` for that class.

- [ ] **Step 1: Write the failing tests** (on `SUM_AND_TWO` = `c = 1 + 1; d = 2;`):
  - `a_constant_search_returns_the_sum_and_the_literal`: with the default and with `CAnalysis { materialize_constants: true }`, `search_constant(2)` returns spans that contain both `span_of(src, "1 + 1")` and `span_of(src, "2")` across its matches (one class with both spans when materialized, two classes otherwise).
  - `a_value_nobody_computes_returns_nothing`: `search_constant(99)` is `Ok` and empty.
  - `search_constant_fails_once_the_codebase_is_unusable`: after the existing unsound-rule scenario (`an_unsound_rule_is_an_error_not_a_panic` in `saturate.rs` shows how to get there), `search_constant(3)` is `Err(SearchError::Unusable)`.

- [ ] **Step 2: Run** `cargo test -p csearch-core search_constant` — Expected: compile failure.

- [ ] **Step 3: Implement** `search_constant`: `ensure_usable`, then for each `id` in `self.egraph.ids()` whose `analysis_data(id).0 == Some(value)`, build the `AppliedId` with `self.egraph.mk_identity_applied_id(id)` and collect a `Match`. If `ids()` returns non-canonical ids, dedupe by `find`.

- [ ] **Step 4: Run** `cargo test --workspace` — Expected: all pass.

- [ ] **Step 5: Commit** `feat: search a code base by constant value`.

---

### Task 5: Point the roadmap at the design

**Files:**
- Modify: `docs/superpowers/specs/2026-12-10-roadmap-design.md` (item 3 section)

- [ ] **Step 1:** In item 3, mark steps A and B done and point them at `2026-12-12-compile-pattern-design.md`; keep step C and the open fork item for ground sub-terms.
- [ ] **Step 2: Commit** `docs: point roadmap item 3 at the compile_pattern design`.
