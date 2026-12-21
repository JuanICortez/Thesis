# Search Side: Load a Unit and Match a First Pattern Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Load a `LoweredUnit` into an e-graph and answer S-expression queries for a simple assignment and a binary operation.

**Architecture:** `codebase.rs` gets a `CodeBase` that owns an `EGraph<CSubset, CAnalysis>` plus the unit's reporting fields. Two search methods sit on it: plain e-matching (`ematch_all`) for a shape anywhere, and `PoSearcher` over `Body` nodes for statement sequences with `...`. Tests go from C source through every stage.

**Tech Stack:** Rust, the vendored `slotted-egraphs` fork (`Pattern`, `ematch_all`, `PoSearcher`, `PoToken`, `PoMatch`).

**Spec:** `docs/superpowers/specs/2026-12-08-search-first-pattern-design.md`

## Global Constraints

- Patterns are S-expressions over `CSubset`; `?x` is a pattern variable, `$x` is a slot.
- No spans: `CAnalysis` span data stays empty; `load` drops `LoweredUnit.spans`.
- No `Match` type of csearch's own: return the fork's `Subst` and `PoMatch`.
- A bad pattern is a `Result::Err`, never a panic.
- Doc comments say what the item does, nothing else; comments at most 2 lines.
- Scratch files go in `.tmp/` in the session folder, not `/tmp`.
- Code inspection uses `ast-grep`, not grep.

## Review Focus

- A pattern that matches nothing returns `Ok(vec![])`, not an error.
- A malformed pattern (`"(add ?a"`) returns `Err`.
- A unit where nothing lowered (empty e-graph body) is searchable and returns no matches.
- The same assignment in two functions yields two matches, not one.
- A statement pattern with no `...` matches only a body of exactly that length; `[p, "..."]` only reaches a statement at the start of a chain (pinned in Task 3).
- `["..."]` alone matches a non-empty body.

---

### Task 1: `CodeBase::load`

**Files:**
- Modify: `crates/csearch-core/src/codebase.rs` (currently a one-line stub)
- Test: same file, `#[cfg(test)] mod tests`

**Interfaces:**
- Consumes: `LoweredUnit { expr: RecExpr<CSubset>, skipped: Vec<Skipped>, lowered: usize, seen: usize, .. }` from `crate::subset`; `build_translation_unit` (`crate::translate`), `normalize` (`crate::normalize`), `lower_translation_unit` (`crate::subset`).
- Produces:
  - `pub struct CodeBase { egraph: EGraph<CSubset, CAnalysis>, root: AppliedId, pub skipped: Vec<Skipped>, pub lowered: usize, pub seen: usize }`
  - `pub fn CodeBase::load(unit: LoweredUnit) -> CodeBase`
  - test helper `fn code_base(src: &str) -> CodeBase` (build, normalize, lower, load) used by Tasks 2 and 3.

- [ ] **Step 1: Write the failing tests**
  - `load_keeps_the_unit_reporting`: `code_base("int f(int x) { goto end; return x; } int g(int y) { return y; }")` has `(lowered, seen) == (1, 2)` and `skipped.len() == 1`.
  - `load_adds_the_unit_to_the_egraph`: `code_base("int f(void) { return 0; }")`: `egraph.enodes_applied(&egraph.find_applied_id(&root))` contains a `CSubset::Unit` node with one element.
  - `an_empty_source_loads`: `code_base("")` has `lowered == 0`.
- [ ] **Step 2: Run** `cargo test -p csearch-core codebase` — expect compile FAIL (`CodeBase` undefined).
- [ ] **Step 3: Implement** `CodeBase` and `load` in `codebase.rs`: `EGraph::new(CAnalysis)`, `add_expr(unit.expr)` for the root, copy the three reporting fields.
- [ ] **Step 4: Run** `cargo test -p csearch-core codebase` — expect PASS.
- [ ] **Step 5: Commit** `git add crates/csearch-core/src/codebase.rs && git commit -m "Added CodeBase::load for a lowered unit"` (end with the Co-Authored-By line from the session attribution).

### Task 2: `search_expr`

**Files:**
- Modify: `crates/csearch-core/src/codebase.rs`
- Test: same file

**Interfaces:**
- Consumes: `CodeBase`, `code_base` from Task 1; `Pattern::<CSubset>::parse`, `ematch_all`, `Subst` from `slotted_egraphs`.
- Produces:
  - `pub enum SearchError { Pattern(ParseError) }` (confirm the `ParseError` path exported by the fork; implement `From<ParseError>`).
  - `pub fn CodeBase::search_expr(&self, pattern: &str) -> Result<Vec<Subst>, SearchError>`

- [ ] **Step 1: Write the failing tests** (all via `code_base` on C source)
  - `a_binary_operation_is_found`: `"int f(int a, int b) { int c; c = a + b; return c; }"`, `search_expr("(add ?a ?b)")` has `len() == 1`.
  - `a_binary_operation_is_found_nested_in_an_assignment`: `"int f(int a) { int c; c = a * 2 + 1; return c; }"`, `search_expr("(mul ?a ?b)")` has `len() == 1` (nested inside the `add`).
  - `a_pattern_with_no_match_is_empty`: `search_expr("(sub ?a ?b)")` on the first source returns `Ok` with `len() == 0`.
  - `a_malformed_pattern_is_an_error`: `search_expr("(add ?a")` is `Err(SearchError::Pattern(_))`.
  - `a_repeated_variable_needs_the_same_class`: `"int f(int a, int b) { return a + a; }"` → `search_expr("(add ?x ?x)").len() == 1`; with `"... return a + b; }"` → `0`.
  - `an_empty_unit_has_no_matches`: `code_base("")`, `search_expr("(add ?a ?b)")` is `Ok` and empty.
- [ ] **Step 2: Run** `cargo test -p csearch-core codebase::tests::a_binary` — expect FAIL (method missing).
- [ ] **Step 3: Implement** `search_expr`: parse with `Pattern::parse` mapping the error through `SearchError`, then `ematch_all(&self.egraph, &pattern)`. Counts depend on how many e-classes hold the node, so if a count is off, print `egraph` shape once and fix the assertion to the real number of distinct sites, not the other way round.
- [ ] **Step 4: Run** `cargo test -p csearch-core codebase` — expect PASS.
- [ ] **Step 5: Commit** `git commit -m "Added expression search over a CodeBase"` (attribution line).

### Task 3: `search_statements`

**Files:**
- Modify: `crates/csearch-core/src/codebase.rs`
- Test: same file

**Interfaces:**
- Consumes: `CodeBase`, `code_base`, `SearchError` from Tasks 1–2; `PoSearcher`, `PoToken`, `PoMatch`, `Searcher`, `PartialOrder` from `slotted_egraphs`.
- Produces: `pub fn CodeBase::search_statements(&self, tokens: &[&str]) -> Result<Vec<PoMatch>, SearchError>`; `"..."` becomes `PoToken::Ellipsis`, anything else `PoToken::Elem(Pattern::parse(..)?)`; `get_po` returns the order of a `CSubset::Body` node (confirm its field path: `MultiBind.elem`).

A match must account for every statement of the body, and each pattern element can only take a statement whose predecessors are already consumed. So a pattern with no `...` matches only a body of exactly its own length, a trailing `...` alone anchors the first element at the start of a chain, and "any assign" needs `...` on both sides. The sources below avoid declarations and returns so the statement order is certain; confirm each body's element count once by printing the lowered expression.

  - `a_lone_assignment_matches_without_an_ellipsis`: `"void f(int a, int c) { c = a; }"`, `search_statements(&["(assign ?l ?r)"])` has `len() == 1`.
  - `a_bare_pattern_must_cover_the_whole_body`: `"void f(int a, int c, int d) { c = a; d = c; }"`, `search_statements(&["(assign ?l ?r)"])` has `len() == 0`.
  - `a_trailing_ellipsis_only_reaches_the_start_of_a_chain`: same source, `&["(assign ?l ?r)", "..."]` has `len() == 1` (the second assign reads `c`, so it is not at the start).
  - `an_ellipsis_on_both_sides_finds_any_assignment`: same source, `&["...", "(assign ?l ?r)", "..."]` has `len() == 2`.
  - `the_same_assignment_in_two_functions_matches_twice`: two functions each `{ c = a; }` with `&["(assign ?l ?r)"]` → `len() == 2`.
  - `statements_respect_order`: with `c = a; d = c;`, `&["(assign ?x ?y)", "(assign ?z ?w)"]` has `len() == 1`.
  - `an_ellipsis_alone_matches_a_body`: `&["..."]` is `Ok` with `len() >= 1` on a non-empty body.
  - `a_malformed_statement_pattern_is_an_error`: `&["(assign ?l"]` is `Err`.
  - `an_assignment_of_a_binary_op`: `"void f(int a, int b, int c) { c = a + b; }"`, `&["(assign ?l (add ?a ?b))"]` has `len() == 1`.
  - `a_unit_with_nothing_lowered_has_no_statement_matches`: `code_base("int f(void) { goto end; return 0; }")`, `&["...", "(assign ?l ?r)", "..."]` is `Ok` and empty.
- [ ] **Step 2: Run** `cargo test -p csearch-core codebase::tests::an_assign` — expect FAIL.
- [ ] **Step 3: Implement** `search_statements`: map tokens, build `PoSearcher { pattern, get_po }`, call `Searcher::search(&self.egraph)`. Note `get_po` is a `fn` pointer, so it must be a named function, not a closure.
- [ ] **Step 4: Run** `cargo test -p csearch-core` — expect the whole crate PASS.
- [ ] **Step 5: Update memory/status** (`cst-to-cast-refactor-status.md`: search side built, spans and front ends next) and commit `git commit -m "Added statement-sequence search over a CodeBase"` (attribution line).
