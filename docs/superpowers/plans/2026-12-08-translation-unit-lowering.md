# Translation-Unit Lowering Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lower a whole `TranslationUnit` into one `Unit` node over its lowered `Fn` nodes, skipping and reporting what does not lower.

**Architecture:** Add `Unit(PartialOrder)` to `CSubset`. A new `subset/lower/unit.rs` lowers each function with `lower_function`, keeps the ones that succeed as the elements of a `PartialOrder` with no edges, and records the rest as `Skipped`.

**Tech Stack:** Rust, crate `csearch-core`, the vendored fork `crates/slotted-egraphs` (`RecExpr`, `PartialOrder`, `define_language!`).

**Spec:** `docs/superpowers/specs/2026-12-08-translation-unit-lowering-design.md`. Builds on `docs/superpowers/plans/2026-12-07-stage3-lowering.md` (`lower_function`, `Lowered`, `assemble`).

## Global Constraints

- Run all commands from the repo root `/home/juan.cortez/Tesis/Thesis`; the package is `csearch-core`.
- Code analysis and searches use `ast-grep`, not grep.
- Docstrings say only what the function does; comments are at most 2 lines and only for non-obvious code.
- Temporary files go in a `.tmp/` folder in the session's directory, never `/tmp`.
- Commit messages end with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.
- The unit's `PartialOrder` has **no edges**: pass `Vec::new()` as the edges.
- A function that fails `lower_function` is skipped whole; it never fails the unit.
- Not in scope: call edges, cross-unit sharing, the parameter-versus-local collision, `PartialOrder::from_syntax` (the fork returns `None`, so a `Unit` has no text round trip).

## Review Focus

- A unit where no function lowers is a valid `Unit` with no elements (`lowered == 0`, `seen > 0`).
- An empty source gives an empty `Unit` and no `skipped`.
- Two identical functions are two elements and add to an e-graph without panicking (a header included twice can produce this).
- A global or typedef is listed in `skipped` with no name and is not counted in `seen`.
- Two functions with equal bodies share a body class in the e-graph, and a skipped function leaves no trace in the root.

---

### Task 1: The `Unit` node

**Files:**
- Modify: `crates/csearch-core/src/lang.rs`

**Interfaces:**
- Consumes: `slotted_egraphs::{AppliedId, PartialOrder}`.
- Produces: `CSubset::Unit(PartialOrder) = "unit"` (existing variants unchanged).

- [ ] **Step 1: Write the failing tests** in `lang.rs`'s `tests` module, reusing `placeholder()` and `occurrences()`:
  - `unit_children_are_its_functions`: `Unit(PartialOrder::new(vec![placeholder(); 3], vec![]))` has 3.
  - `a_unit_has_no_order_between_its_functions`: the same node's `order` is empty.

- [ ] **Step 2: Run** `cargo test -p csearch-core lang::`. Expected: compile error (`Unit` missing).

- [ ] **Step 3: Add `Unit(PartialOrder) = "unit"`** to the `define_language!` invocation, after `Fn`.

- [ ] **Step 4: Run** `cargo test -p csearch-core`. Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add crates/csearch-core/src/lang.rs
git commit -m "Added a Unit node for a translation unit's functions"
```

---

### Task 2: `lower_translation_unit`

**Files:**
- Create: `crates/csearch-core/src/subset/lower/unit.rs`
- Modify: `crates/csearch-core/src/subset/mod.rs` (`pub mod unit;` and `pub use unit::{lower_translation_unit, LoweredUnit, Skipped};`)
- Modify: `crates/csearch-core/src/subset/lower/` (make `placeholder` `pub(super)`)
- Modify: `crates/csearch-core/CST_TO_CAST_PLAN.md`

**Interfaces:**
- Consumes: Task 1's `Unit`; `lower_function`, `UnsupportedError`, `Lowered`, `assemble`, `placeholder` from `subset/lower/`; `cast::{TranslationUnit, ItemKind, Identifier}`; `span::{Span, SpanTree}`.
- Produces:
  - `pub struct Skipped { pub name: Option<Identifier>, pub error: UnsupportedError }`, deriving `Debug, Clone, PartialEq, Eq`.
  - `pub struct LoweredUnit { pub expr: RecExpr<CSubset>, pub spans: SpanTree, pub skipped: Vec<Skipped>, pub lowered: usize, pub seen: usize }`.
  - `pub fn lower_translation_unit(unit: &TranslationUnit) -> LoweredUnit`.

Behavior: items are visited in source order. `ItemKind::Function` counts toward `seen`; if `lower_function` returns `Ok`, it counts toward `lowered` and becomes an element, otherwise it becomes `Skipped { name: Some(function name), error }`. `ItemKind::Unsupported { kind }` becomes `Skipped { name: None, error: UnsupportedError { kind, span: item.span } }` and is not counted in `seen`. The root is `Unit(PartialOrder::new(placeholders, vec![]))` over the lowered functions, with span `unit.span`; its `SpanTree` children are the functions' trees in the same order.

**Learning style:** Juan writes the per-item `match` that decides what is skipped and what is counted. Leave a single `TODO(human)` there, with the rest in place.

- [ ] **Step 1: Write the failing tests.** Helper `unit_of(src: &str) -> LoweredUnit` runs `build_translation_unit`, `normalize`, then `lower_translation_unit`. Tests:
  - `every_function_that_lowers_is_an_element_in_source_order`: `int f(int x) { return x; } int g(int y) { return y + 1; }` → root is `Unit`, 2 children that are `Fn`s named `f` then `g`, empty order, `skipped` empty, `lowered == 2`, `seen == 2`.
  - `a_function_that_fails_is_skipped_and_reported`: `f` fine, `g` holds `goto end;` → 1 child, one `Skipped` named `g` whose `error.span` is the `goto` statement's span, `lowered == 1`, `seen == 2`.
  - `an_unsupported_item_is_listed_but_not_counted_as_a_function`: `int x = 3; int f(void) { return 0; }` → one `Skipped` with `name == None`, `seen == 1`, `lowered == 1`.
  - `a_unit_where_nothing_lowers_is_an_empty_unit` (Review Focus): only a failing function → `Unit` with 0 children, `lowered == 0`, `seen == 1`.
  - `an_empty_source_is_an_empty_unit` (Review Focus): `""` → 0 children, `skipped` empty, `seen == 0`.
  - `two_identical_functions_are_two_elements` (Review Focus): `int f(void) { return 0; } int f(void) { return 0; }` → 2 children, and `EGraph::<CSubset, CAnalysis>::add_expr` of the root does not panic.
  - `functions_with_equal_bodies_share_a_body_class` (Review Focus): `int f(int a) { return a + 1; } int g(int b) { return b + 1; }` added to one e-graph; the two `Fn` bodies are `eg.eq`, the two `Fn` nodes are not.
  - `the_span_tree_mirrors_the_unit`: at every node the `SpanTree` and `RecExpr` child counts agree, the root span is the unit's, and each child's span is its function's.

- [ ] **Step 2: Run** `cargo test -p csearch-core subset::lower::unit`. Expected: compile errors (nothing defined).

- [ ] **Step 3: Implement `lower_translation_unit(unit: &TranslationUnit) -> LoweredUnit` in `subset/lower/unit.rs`**, with the types above. Build the root with `assemble(CSubset::Unit(PartialOrder::new(vec![placeholder(); n], Vec::new())), unit.span, lowered_functions)`.

- [ ] **Step 4: Run** `cargo test -p csearch-core`. Expected: all pass.

- [ ] **Step 5: Update the plan doc.** In `CST_TO_CAST_PLAN.md`, under "CSubset growth", replace "Not yet built: the translation-unit-level `PartialOrder`" with a pointer to `subset/lower/unit.rs`, and note that `seen` excludes unnameable function definitions, which stage 1 reports as `Unsupported` items, so the "N% lowered" figure slightly overstates.

- [ ] **Step 6: Commit**

```bash
git add crates/csearch-core
git commit -m "Added lowering of a translation unit into a Unit node"
```
