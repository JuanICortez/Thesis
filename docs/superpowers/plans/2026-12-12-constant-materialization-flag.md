# Constant Materialization Flag Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make `CAnalysis` always know constant values but add and union `Num(n)` into the e-graph only when a flag asks for it, off by default, with a CLI opt-in.

**Architecture:** `CAnalysis` becomes a struct with one `bool` field read only by `modify`; `make` and `merge` are untouched. The setting travels with the e-graph (`eg.analysis`), so `saturate` reuses it instead of building a fresh `CAnalysis`. `CodeBase::load` keeps its signature and uses the default; `load_with` takes an explicit analysis.

**Tech Stack:** Rust, the in-repo `slotted-egraphs` fork, `clap` in `csearch-cli`.

**Spec:** `docs/adr/0001-constants-are-known-not-materialized.md` (roadmap context: `docs/superpowers/specs/2026-12-10-roadmap-design.md`, item 2).

## Global Constraints

- Constant values stay in `CAnalysis::Data.0` always; `make`/`merge` must not read the flag (rule conditions `const`/`nonzero` and the unsound-rule `assert_eq` depend on it).
- Default is **off**: `CAnalysis::default()` does not materialize.
- Spans are always computed; the flag never touches them.
- Item 3 (value matching of ground patterns) is **out of scope**; until it lands, searching `2` with the default returns only the literal.
- Code comments at most 2 lines; docstrings say what, not why. Temporary files go in `.tmp/` of the session folder.

## Review Focus

- Saturating a codebase loaded with materialization on must keep it on (a fresh `CAnalysis::default()` in `saturate` would silently turn it off): pinned in Task 2.
- A rule with `:when (const ?b)` or `(nonzero ?b)` still fires on literals with the default: pinned by the existing saturate tests, which must stay green unchanged.
- `(add ?a ?b)` on code holding `1 + 1` and `2` returns only the sum's span by default and both spans with the flag: pinned in Tasks 2 and 3.
- An unsound rule (equating different constants) is still caught with the default: pinned in Task 2.
- Folded values of nested arithmetic (`(1 + 1) * 3`) are still known with the flag off: pinned in Task 1.

---

### Task 1: The flag on `CAnalysis`

**Files:**
- Modify: `crates/csearch-core/src/analysis.rs` (struct and `modify`)
- Modify: `crates/csearch-core/src/lang.rs:152`, `crates/csearch-core/src/subset/tests/mod.rs:88,100`, `crates/csearch-core/src/subset/tests/lower_tu.rs:103,118`: replace the `CAnalysis` value with `CAnalysis::default()`
- Modify: `docs/adr/0001-constants-are-known-not-materialized.md`: rename `const_folding` to `materialize_constants` where it names the field
- Test: inline `#[cfg(test)] mod tests` in `analysis.rs`

**Interfaces:**
- Produces: `pub struct CAnalysis { pub materialize_constants: bool }` deriving `Default, Clone` (default `false`). Later tasks construct it as `CAnalysis { materialize_constants: true }` or `CAnalysis::default()`.

- [ ] **Step 1: Write the failing tests** in `analysis.rs`, using `EGraph::<CSubset, CAnalysis>::new(..)`, `RecExpr::<CSubset>::parse`, `add_expr`, `eg.eq`, `analysis_data(id.id).0`:
  - `constants_are_known_but_not_unioned_by_default`: add `(add 1 1)` and `2`; assert `analysis_data(sum.id).0 == Some(2)` and `!eg.eq(&sum, &two)`.
  - `materializing_unions_the_constant_with_the_expression`: same with `CAnalysis { materialize_constants: true }`; assert `eg.eq(&sum, &two)`.
  - `nested_arithmetic_is_known_without_materializing`: add `(mul (add 1 1) 3)`; assert `.0 == Some(6)` with the default.

- [ ] **Step 2: Run** `cargo test -p csearch-core analysis` — expect a compile failure (no such field).

- [ ] **Step 3: Implement.** Replace `pub struct CAnalysis;` with the struct above (keep `Default, Clone`); in `modify`, return early when `!eg.analysis.materialize_constants`. Update the five construction sites listed to `CAnalysis::default()`. Delete the stale commented-out `ConstFolding`/`SpanAnalysis` block only if it is still there and unrelated; otherwise leave it. Rename the field in the ADR text.

- [ ] **Step 4: Run** `cargo test -p csearch-core` — expect all pass (existing `const`/`nonzero` saturate tests stay green because literals are still known).

- [ ] **Step 5: Commit** `git add -A crates/csearch-core docs/adr && git commit -m "feat: make constant materialization optional in CAnalysis"` (end with the Co-Authored-By line).

---

### Task 2: `CodeBase::load_with` and a `saturate` that keeps the setting

**Files:**
- Modify: `crates/csearch-core/src/codebase/mod.rs:54` (`load`)
- Modify: `crates/csearch-core/src/codebase/saturate.rs:54-55`
- Test: `crates/csearch-core/src/codebase/tests/loading.rs`, `crates/csearch-core/src/codebase/tests/saturate.rs`; add a helper `code_base_with(src: &str, analysis: CAnalysis) -> CodeBase` in `codebase/tests/mod.rs` next to `code_base`

**Interfaces:**
- Consumes: `CAnalysis { materialize_constants }` from Task 1.
- Produces: `CodeBase::load_with(unit: LoweredUnit, analysis: CAnalysis) -> CodeBase`; `CodeBase::load(unit)` calls it with `CAnalysis::default()`.

- [ ] **Step 1: Write the failing tests.** In `loading.rs`, with `const SUM_AND_TWO: &str = "void f(int c, int d) { c = 1 + 1; d = 2; }"`:
  - `a_sum_and_its_value_are_separate_matches_by_default`: `search_expr("(add ?a ?b)")` has one match whose `spans == [span_of(src, "1 + 1")]`.
  - `materializing_merges_the_value_into_the_sum`: with `code_base_with(.., CAnalysis { materialize_constants: true })`, the same search has one match with two spans (`1 + 1` and `2`). (`span_of` lives in `saturate.rs`; move it to `tests/mod.rs` if both need it.)
  In `saturate.rs`:
  - `saturate_keeps_the_materialization_setting`: load `SUM_AND_TWO` with materialization on, add no rules, `saturate(&SaturationLimits::default())`, then assert `(add ?a ?b)` still returns the merged two spans.
  - `an_unsound_rule_is_still_caught_by_default`: reuse the existing unsound-rule test's rule and source if there is one; otherwise a rule `("bad", "(add ?a ?b)", "7")` on `1 + 1` loaded with the default must make `saturate` return `Err(SaturateError::UnsoundRule(_))`.

- [ ] **Step 2: Run** `cargo test -p csearch-core codebase` — expect compile failure (`load_with` missing).

- [ ] **Step 3: Implement** `load_with` by moving the body of `load` into it with `EGraph::new(analysis)`. In `saturate`, take `let analysis = self.egraph.analysis.clone();` before the `mem::replace`, build the placeholder with `EGraph::new(analysis.clone())` and `Runner::new(analysis)`.

- [ ] **Step 4: Run** `cargo test -p csearch-core` — expect all pass.

- [ ] **Step 5: Commit** `feat: load CodeBase with an explicit analysis and keep it across saturation`.

---

### Task 3: CLI opt-in

**Files:**
- Modify: `crates/csearch-cli/src/lib.rs` (`Options`, `run`), `crates/csearch-cli/src/main.rs` (`Cli`, `resolve`)
- Test: `crates/csearch-cli/src/lib.rs` tests module and `crates/csearch-cli/tests/cli.rs`

**Interfaces:**
- Consumes: `CodeBase::load_with`, `CAnalysis` (reachable as `csearch_core::analysis::CAnalysis`; make the module `pub` in `csearch-core/src/lib.rs` if it is not).
- Produces: `Options.materialize_constants: bool` (default `false` via the existing `Default` derive); CLI flag `--materialize-constants`.

- [ ] **Step 1: Write the failing tests.** Source `"void f(int c, int d) {\n    c = 1 + 1;\n    d = 2;\n}\n"`, pattern `(add ?a ?b)`:
  - in `lib.rs`: `run` with `Options::default()` gives `"1 match\n2 |     c = 1 + 1;\n"`; with `Options { materialize_constants: true, ..Options::default() }` gives `"1 match\n2 |     c = 1 + 1;\n3 |     d = 2;\n"`.
  - in `tests/cli.rs`: the same two outputs through the binary, with and without `--materialize-constants`.

- [ ] **Step 2: Run** `cargo test -p csearch-cli` — expect failure.

- [ ] **Step 3: Implement.** Add the `Options` field; in `run` call `CodeBase::load_with(unit, CAnalysis { materialize_constants: options.materialize_constants })`; add a `#[arg(long)] materialize_constants: bool` to `Cli` with the doc line "Union each known constant with its expression, so a sum and its value share spans." and copy it into `Options` in `resolve`.

- [ ] **Step 4: Run** `cargo test --workspace` — expect all pass.

- [ ] **Step 5: Commit** `feat: add --materialize-constants to the CLI`.

---

### Task 4: Record the status

**Files:**
- Modify: `docs/superpowers/specs/2026-12-10-roadmap-design.md` (item 2 section: replace the `const_folding`/`--no-const-fold` text with a pointer to ADR 0001; keep the item-3 constraint line)

- [ ] **Step 1:** Edit the item-2 section accordingly and mark it done.
- [ ] **Step 2: Commit** `docs: point roadmap item 2 at ADR 0001`.
