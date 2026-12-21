# Constant Folding Stage Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move constant folding out of `CAnalysis` into a CAst → CAst stage (`fold_constants`) that runs after `normalize`, and simplify the analysis to spans plus a literal-only constant.

**Architecture:** A new `fold` module in `csearch-core` mutates `Int` operands bottom-up in place, so a folded node keeps the span of the whole original expression. The CLI, Python bindings and pattern wrapping chain it after `normalize`. `CAnalysis` loses its flag, `modify` and the arithmetic in `make`; the CLI and Python options for materialization are removed.

**Tech Stack:** Rust workspace (`csearch-core`, `csearch-cli`, `csearch-py` with pyo3/maturin), `slotted-egraphs` fork.

**Spec:** `docs/superpowers/specs/2026-12-21-fold-constants-stage-design.md` (supersedes `docs/adr/0001-constants-are-known-not-materialized.md`).

## Global Constraints

- Branch `fold-constants`; commit by explicit path (the working tree holds unrelated uncommitted files); end every commit message with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.
- Fold exactly `+ - * / % << >>` (`BinOp::{Add,Sub,Mul,Div,Mod,Shl,Shr}`); never comparisons, `And`, `Or`.
- Decline (leave the expression as written) on overflow, division or remainder by zero, a shift outside `0..64`, or a left shift that loses set bits. Never narrow, never panic.
- The fold stage is idempotent and never introduces `Unsupported`.
- Code analysis uses `ast-grep`, not grep. Docstrings say only what the item does; comments are at most 2 lines and only for hard-to-follow code. Scratch files go in a `.tmp/` folder in the session's directory, never `/tmp`.
- Run all Rust checks from the repo root: `cargo test --workspace` (Python: build with `maturin develop` from `crates/csearch-py`, then `pytest crates/csearch-py/tests`).

## Review Focus

- `1 / 0`, `1 % 0` and `9223372036854775807 + 1` stay as written and do not panic (Task 1).
- A partly constant expression folds its constant part: `a + (1 + 2)` becomes `a + 3`; a call argument `g(1 + 2)` becomes `g(3)`; a loop or `if` condition folds too (Task 1).
- A ground pattern and the source agree: pattern `1 + 1` and a source `2` both become `2`, so one finds the other (Task 2).
- Source tests that searched `(add ?a ?b)` over a constant sum such as `1 + 2` now find nothing; they must use a non-constant sum (Task 2).
- The `const`/`nonzero` rule conditions still hold for a divisor that was written as arithmetic, e.g. `a % (3 - 1)` (Task 3).
- A rule that equates two different literals still trips the unsound-rule assertion in `merge` (Task 3).

---

### Task 1: The `fold` module

**Files:**
- Create: `crates/csearch-core/src/fold.rs`
- Modify: `crates/csearch-core/src/lib.rs` (declare `pub mod fold;` and add the stage to the header comment), `crates/csearch-core/src/normalize/mod.rs` (`mod walk;` → `pub(crate) mod walk;`, `#[cfg(test)] mod testing;` → `#[cfg(test)] pub(crate) mod testing;`), `crates/csearch-core/src/normalize/walk.rs` (`for_each_statement_mut` → `pub(crate)`), `crates/csearch-core/src/normalize/testing.rs` (move `unsupported_counts` here from `normalize/mod.rs` tests as `pub(crate) fn`, add CORPUS entries below)
- Test: `crates/csearch-core/src/fold.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: `crate::cast::{TranslationUnit, Expression, ExprKind, BinOp, Statement, StmtKind, ItemKind}`; `crate::normalize::walk::for_each_statement_mut(&mut Compound, &mut impl FnMut(&mut Statement))`.
- Produces: `pub fn fold_constants(unit: TranslationUnit) -> TranslationUnit`; `crate::normalize::testing::unsupported_counts(&TranslationUnit) -> HashMap<String, usize>`.

- [ ] **Step 1: Add CORPUS inputs and write the failing tests.** Append to `CORPUS`: `"int f(int a) { return a + (1 + 2) * 3; }"`, `"int f(int a) { return 1 / 0 + 9223372036854775807 + 1; }"`, `"int f(int n) { while (n < 2 * 5) { g(1 + 2); n = n + 1; } return 0; }"`. In `fold.rs` tests, with helper `folded(src) -> String = dump(&fold_constants(lower(src)))` and `same(a, b)` asserting `folded(a) == dump(&lower(b))`:
  - `folds_each_supported_operator`: `return 1 + 2;`→`return 3;`, `return 5 - 2;`→`return 3;`, `return 3 * 4;`→`12`, `return 7 / 2;`→`3`, `return 7 % 3;`→`1`, `return 1 << 3;`→`8`, `return 16 >> 2;`→`4`.
  - `remainder_and_shift_follow_c_truncation_through_negatives`: stage 1 has no unary minus, so negatives are written `0 - n`. Compare `return (0 - 7) % 3;` against the dump of the folded `return 0 - 1;` (both `Int(-1)`), and `return (0 - 8) >> 1;` against the folded `return 0 - 4;`.
  - `declines_when_the_result_is_undefined`: each of `1 / 0`, `1 % 0`, `1 << 64`, `1 >> 64`, `1 << (0 - 1)`, `4611686018427387904 << 2`, `9223372036854775807 + 1` folds to a dump equal to its own unfolded dump.
  - `folds_inside_non_constant_expressions`: `return a + (1 + 2);`→`return a + 3;`; `g(1 + 2);`→`g(3);`; `while (n < 2 * 5) { n = n; }`→ condition `10`; `if (1 + 1) { g(); }` condition `2`.
  - `the_folded_node_spans_the_whole_expression`: for `int f(void) { return 1 + 2; }`, the `Return` expression's `span` after folding equals `Span::new(start, start + "1 + 2".len())` with `start = src.find("1 + 2")`.
  - `fold_is_idempotent` and `fold_never_introduces_unsupported` over `CORPUS` (mirror the two contract tests in `normalize/mod.rs`, using `unsupported_counts`).
  - `fold_is_not_vacuous`: some `CORPUS` entry changes under `fold_constants`.

- [ ] **Step 2: Run** `cargo test -p csearch-core fold` — expected: compile error (`fold_constants` undefined).

- [ ] **Step 3: Implement `fold_constants` in `fold.rs`.** Walk each `ItemKind::Function` body with `for_each_statement_mut`, calling a private `fold_statement(&mut Statement)` that folds the expressions the statement itself holds (`Declaration.value`, `Assign.{lhs,rhs}`, `CompoundAssign.{lhs,rhs}`, `IncDec.target`, `ExprStmt`, `Return`, `If`/`While`/`DoWhile` `condition`, `For.condition`; not nested bodies, which the walker visits). A private recursive `fold_expression(&mut Expression)` folds `BinaryOp` operands and `Call` args first, then, for the seven operators with both operands `ExprKind::Int`, sets `expression.kind = ExprKind::Int(v)` (span untouched). Move `shift_left` and `shift_right` out of `analysis.rs` into `fold.rs`; operator table: `i64::checked_{add,sub,mul,div,rem}` plus the two shift helpers.

- [ ] **Step 4: Run** `cargo test -p csearch-core fold normalize` — expected: all PASS (including the moved `unsupported_counts` use in the normalize contract tests).

- [ ] **Step 5: Commit** `git add crates/csearch-core/src/fold.rs crates/csearch-core/src/lib.rs crates/csearch-core/src/normalize && git commit -m "Add the fold_constants stage"`.

### Task 2: Wire the stage and update tests that assumed unfolded sums

**Files:**
- Modify: `crates/csearch-cli/src/lib.rs` (line ~72), `crates/csearch-py/src/codebase.rs` (line ~28), `crates/csearch-core/src/pattern/wrap.rs` (line ~89): chain `fold_constants(normalize(build_translation_unit(..)))`.
- Modify tests: `crates/csearch-core/src/codebase/tests/mod.rs` (`code_base`, `code_base_with` helpers chain the stage too), `crates/csearch-core/src/codebase/tests/loading.rs`, `crates/csearch-core/src/codebase/tests/saturate.rs`, `crates/csearch-core/src/pattern/tests.rs`, `crates/csearch-cli/src/lib.rs` tests, `crates/csearch-cli/tests/cli.rs`, `crates/csearch-py/tests/{test_cli_parity,test_rules,test_search}.py`.

**Interfaces:**
- Consumes: `csearch_core::fold::fold_constants(TranslationUnit) -> TranslationUnit` (Task 1).
- Produces: every production entry point folds; the flag still exists and is removed in Task 3.

- [ ] **Step 1: Write the failing tests.**
  - `codebase/tests/loading.rs`: replace `a_sum_and_its_value_are_separate_matches_by_default` and `materializing_merges_the_value_into_the_sum` with `a_constant_sum_is_folded_before_loading`: on `SUM_AND_TWO`, `search_expr("(add ?a ?b)")` is empty; `search_expr("2")` is one match whose spans contain both `span_of(SUM_AND_TWO, "1 + 1")` and `span_of(SUM_AND_TWO, "2")`.
  - `pattern/tests.rs`: change `a_ground_expression_stays_structural` to expect `["2"]` for `expr("1 + 1")`, renamed `a_ground_expression_is_folded_like_the_source`.
  - `codebase/tests/saturate.rs`: delete `saturate_keeps_the_materialization_setting`.
  - CLI (`lib.rs` tests and `tests/cli.rs`): replace the default-separate and materialize tests with one `a_constant_sum_is_found_by_its_value`: searching `2` over `SUM_AND_TWO` prints `"1 match\n2 |     c = 1 + 1;\n3 |     d = 2;\n\n"`; searching `(add ?a ?b)` prints no match (use the zero-match text `run` already produces).

- [ ] **Step 2: Run** `cargo test --workspace` — expected: the new tests FAIL until the call sites chain the stage; note every other failing test.

- [ ] **Step 3: Chain `fold_constants` at the three production sites and the codebase test helpers.** Then fix each remaining failing test whose source has a constant sum searched as `add` (known: `crates/csearch-py/tests/test_search.py` and `test_cli_parity.py` use `return 1 + 2;`, `test_rules.py` uses `from_source("int f() { return 1 + 2; }")`, `saturate.rs:207`): give them a non-constant sum (`int f(int a) { return a + 2; }`, adjusting the expected span text to `"a + 2"`). Do not change what a test is about.

- [ ] **Step 4: Run** `cargo test --workspace`, then `maturin develop` in `crates/csearch-py` and `pytest crates/csearch-py/tests` — expected: all PASS.

- [ ] **Step 5: Commit** the touched paths with message `Run fold_constants after normalize`.

### Task 3: Simplify `CAnalysis` and remove the materialization option

**Files:**
- Modify: `crates/csearch-core/src/analysis.rs`, `crates/csearch-core/src/codebase/mod.rs` (drop `load_with`; `load` builds `CAnalysis::default()`), `crates/csearch-core/src/codebase/tests/{mod,loading,saturate}.rs` (drop `code_base_with` and its uses), `crates/csearch-cli/src/{lib,main}.rs` (drop `materialize_constants` from `Options` and the `--materialize-constants` flag), `crates/csearch-py/src/codebase.rs` (`from_source(src: &str)`), `crates/csearch-py/python/csearch/*` if a wrapper or stub names the option (find with `ast-grep`/file search).
- Test: `crates/csearch-core/src/analysis.rs`, `crates/csearch-core/src/codebase/tests/saturate.rs`.

**Interfaces:**
- Produces: `pub struct CAnalysis;` deriving `Default, Clone`; `Data = (Option<i64>, SmallHashSet<Span>)` unchanged in shape, where `.0` is `Some(n)` only for `CSubset::Num(n)`. `CodeBase::load(LoweredUnit) -> CodeBase` is the only constructor.

- [ ] **Step 1: Write the failing tests.** In `analysis.rs` tests replace the arithmetic and materialization tests with: `literals_are_known` (`"5"` → `Some(5)`), `arithmetic_is_not_evaluated_by_the_analysis` (`"(add 1 1)"` → `None`), keep `const_folding_ignores_the_new_nodes` renamed `comparisons_are_not_constants`. In `saturate.rs` add `a_divisor_written_as_arithmetic_is_nonzero_after_folding`: the existing `mod-idem` conditional rule applies to a source with `a % (3 - 1) % (3 - 1)`-style nesting (use the same shape as the neighbouring `mod_idempotence_is_gated_on_a_nonzero_divisor` test, with the divisor written `3 - 1`). Add `an_unsound_rule_on_two_literals_still_panics_into_unsound_rule` only if no existing test already pins `SaturateError::UnsoundRule`; check with `ast-grep` first.

- [ ] **Step 2: Run** `cargo test -p csearch-core analysis saturate` — expected: the new tests FAIL (arithmetic still evaluated) or do not compile once the flag is removed.

- [ ] **Step 3: Implement.** `make` returns `Some(n)` for `Num(n)` and `None` otherwise; delete `modify`'s body and the `Analysis::modify` override (default is a no-op), `apply_bin_op`, the shift helpers (already moved) and the stale commented-out block at the top. Remove every `materialize_constants` reference listed above.

- [ ] **Step 4: Run** `cargo test --workspace`, `maturin develop`, `pytest crates/csearch-py/tests` — expected: all PASS; `ast-grep run -l rust -p 'materialize_constants' crates` returns nothing.

- [ ] **Step 5: Commit** the touched paths with message `Reduce CAnalysis to spans and literal constants`.

### Task 4: ADR 0002 and doc updates

**Files:**
- Create: `docs/adr/0002-constants-are-folded-before-the-e-graph.md`
- Modify: `docs/adr/0001-constants-are-known-not-materialized.md` (status line only), `docs/superpowers/specs/2026-12-13-python-front-end-structure-design.md` (remove `materialize_constants=False` from the two API sketches and `--materialize-constants` from the CLI list), `crates/csearch-core/src/normalize/mod.rs` (a one-line pointer in the module docs that folding lives in `crate::fold`)

- [ ] **Step 1: Write ADR 0002** in the format of ADR 0001 (Status accepted, Date 2026-12-21, Context, Decision, Consequences, Alternatives). Decision: `fold_constants` runs after `normalize`; the analysis keeps only literal constants; the flag is removed. Consequences: `(add ?a ?b)` no longer finds a constant sum, a search for its value does; no dynamic folding of constants produced by rules; the CLI and Python option are removed (breaking); ground patterns and source agree. Alternatives: fold as the last `PASSES` entry; keep folding in the analysis.
- [ ] **Step 2:** set ADR 0001 status to `superseded by 0002`; apply the other edits above.
- [ ] **Step 3: Run** `cargo test --workspace` — expected: PASS.
- [ ] **Step 4: Commit** with message `Record ADR 0002: constants are folded before the e-graph`.

---

**Self-review notes:** spec goals map to Task 1 (operators, declines, span, contract), Task 2 (call sites), Task 3 (analysis, removals), Task 4 (ADR). Names used across tasks: `fold_constants`, `unsupported_counts`, `CAnalysis`, `CodeBase::load`. Open calls left to the builder, as the spec allows: whether to add a shared helper for the three call sites (the plan chains explicitly), and the exact wording of ADR 0002.
