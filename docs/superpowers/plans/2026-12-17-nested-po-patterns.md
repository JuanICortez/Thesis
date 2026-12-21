# Nested partial-order patterns (search side) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `search_expr` accepts `...` among the children of a `(body …)`, so a pattern like `(if ?c (body ... (assign ?x ?y) ...) ?e)` finds an `if` whose then-body merely *contains* an assignment.

**Architecture:** The fork's generic `Pattern` gets one new variant, `Pattern::Po`, holding a template node plus a token list (`PoToken`). A new parser entry point `Pattern::parse_po` builds it; one new arm in `ematch_impl` runs the existing `po_match_all` over the node's order, threading the same `State` so variables and slot maps stay consistent across the boundary. csearch-core only switches its pattern parser to the new entry point and handles the new variant in the rule compiler.

**Tech Stack:** Rust workspace; `crates/slotted-egraphs` (the fork, its own git repo on `main`, tests in `tests/` run through `--test entry`), `crates/csearch-core`.

**Spec:** `docs/superpowers/specs/2026-12-17-nested-po-patterns-design.md` (approved by Juan 2026-12-17, nested slot-less bodies only).

## Global Constraints

- Fork changes are additive and generic: no mention of C, `body` or `CSubset` in `crates/slotted-egraphs/src`; they are to be upstreamed.
- Plain `Pattern::parse` behaves exactly as today (no `...` support). Patterns with no `...` match exactly as before.
- Scope: nested, slot-less bodies. A body that binds slots (the function-level `Body`) is **not** matched by the new variant; no panic.
- `get_po` is a function pointer carried on the variant (`fn(&L) -> Option<&PartialOrder>`).
- Docstrings say only what a function does; comments at most 2 lines and only for hard-to-follow code.
- Temporary files go in `.tmp/` in the session's working folder, never `/tmp`. Use `ast-grep` (not grep) for structural code searches.
- Work on branch `nested-po-patterns` in **both** repos (the main repo and `crates/slotted-egraphs`). Fork commits are made inside `crates/slotted-egraphs`, core commits in the main repo. Commit messages end with the attribution trailer from the session's instructions.
- Nothing is committed without Juan asking, so the commit steps below are run only after he says so; until then leave changes in the working tree.

## Review Focus

1. `...` in a rule side is a clean pattern error, never a panic (rules parse with plain `Pattern::parse`).
2. A bare `...` as a whole pattern, or `...` inside a node that is not an order (`(add ... 1)`), is a parse error, never a panic.
3. `(body ...)` and `(body ... ...)` match any body, including the empty `(body)` of an `if` with no `else`.
4. A pattern with more tokens than the body has statements matches nothing.
5. A function-level body pattern (`(fn ?f (body ...))`) returns no matches and does not panic.

---

### Task 1: The `Pattern::Po` variant, `PoToken` derives and `Pattern::parse_po` (fork)

**Files:**
- Modify: `crates/slotted-egraphs/src/rewrite/pomatch.rs` (derives on `PoToken`)
- Modify: `crates/slotted-egraphs/src/rewrite/pattern.rs` (variant, arms in `pattern_subst`, `pattern_to_re`)
- Modify: `crates/slotted-egraphs/src/parse.rs` (`parse_po`, new `ParseError` variants, `Display` arm)
- Modify: any other exhaustive `match` on `Pattern` the compiler reports inside `src/rewrite/` (known: `searcher_applier.rs`, the `vars` impl; its arm is written in Task 2, so here return an empty list)
- Test: `crates/slotted-egraphs/tests/po_match/nested.rs` (new; add `mod nested;` to `tests/po_match/mod.rs`)

**Interfaces:**
- Produces:
  - `PoToken<P>` derives `Clone, Debug, Hash, PartialEq, Eq`.
  - `Pattern::Po { template: L, tokens: Vec<PoToken<Pattern<L>>>, get_po: fn(&L) -> Option<&PartialOrder> }`.
  - `impl<L: Language> Pattern<L> { pub fn parse_po(s: &str, get_po: fn(&L) -> Option<&PartialOrder>) -> Result<Self, ParseError> }`.
  - `ParseError::EllipsisNotInOrder(String)` (carries the node's op name).
  - `Display` for the variant prints `(op tok tok …)` with `...` for ellipses.

- [ ] **Step 1: Write the failing tests** in `tests/po_match/nested.rs`, on `PoLang` and `po_of` from `mod.rs`:
  - `parse_po_builds_an_order_pattern_from_an_ellipsis`: `Pattern::<PoLang>::parse_po("(po ... 5 ...)", po_of)` is `Pattern::Po` with 3 tokens (`Ellipsis, Elem, Ellipsis`), and `to_string()` is `"(po ... 5 ...)"`.
  - `plain_parse_still_rejects_an_ellipsis`: `Pattern::<PoLang>::parse("(po ... 5)")` is `Err`.
  - `an_order_pattern_without_an_ellipsis_stays_an_enode`: `parse_po("(po 5 6)", po_of)` is `Pattern::ENode`.
  - `an_ellipsis_outside_an_order_is_an_error`: `parse_po("(pair ... 5)", po_of)` is `Err(ParseError::EllipsisNotInOrder(op))` with `op == "pair"`.
  - `a_bare_ellipsis_is_an_error`: `parse_po("...", po_of)` is `Err`.
- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry po_match::nested`. Expected: FAIL to compile (`parse_po`, `Pattern::Po` undefined).
- [ ] **Step 3: Implement.**
  - Add the derives to `PoToken`.
  - Add the variant and the two non-matching arms (`pattern_subst`, `pattern_to_re` panic with a message saying a partial-order pattern cannot be instantiated).
  - Thread an `Option<fn(&L) -> Option<&PartialOrder>>` through `parse_pattern`, `parse_pattern_nosubst` and `parse_nested_syntax_elem` (plain `parse` passes `None`).
  - When the option is `Some` and the next token is `Ident("...")` inside a node's children, record a `NestedSyntaxElem::Ellipsis`. Ellipses are left out of `syntax_elems_mock` so the template node is built from the other children as today.
  - After the template is built: if no ellipsis was seen, build `ENode` exactly as today; otherwise require `get_po(&template).is_some()` (else `EllipsisNotInOrder(op)`) and build `Pattern::Po` with tokens in source order. The `Display` arm prints the op (the first `SyntaxElem::String` of `template.to_syntax()`), then each token.
- [ ] **Step 4: Run** the Step 2 command and `cargo build --workspace`. Expected: new tests PASS; the workspace builds except for `csearch-core/src/rewrite/compile.rs` (the two known matches, fixed in Task 3). **Checkpoint rule (spec 7b.1):** list every `Pattern` match the compiler reports. Arms inside `slotted-egraphs/src/rewrite/` and `parse.rs`, and the two in `compile.rs`, are expected. Any other site, or any need to edit `po_match_all` or `ematch_node` rather than call them, means stop and report to Juan (approach C).
- [ ] **Step 5: Commit** (fork repo, only when Juan asks): `git add src tests && git commit -m "Add a partial-order pattern variant and parse_po"`.

### Task 2: Match the variant in `ematch_impl` (fork)

**Files:**
- Modify: `crates/slotted-egraphs/src/rewrite/ematch.rs` (new arm in `ematch_impl`)
- Modify: `crates/slotted-egraphs/src/rewrite/searcher_applier.rs` (`vars` collects variables from the tokens' element patterns)
- Test: `crates/slotted-egraphs/tests/po_match/nested.rs`

**Interfaces:**
- Consumes: Task 1's `Pattern::Po`, `parse_po`; existing `po_match_all`, `state_key`, `ematch_impl(pattern, State, AppliedId, &EGraph) -> Vec<State>`, `nullify_app_ids`.
- Produces: `ematch_all`, `ematch_all_with_roots` and `PoSearcher` now return matches for patterns containing `Pattern::Po` (no signature change).

- [ ] **Step 1: Write the failing tests** in `nested.rs` using `add_po`, `eg.add(PoLang::Pair(..))` and `ematch_all(&eg, &pattern).len()`:
  - Setup: `inner = add_po(eg, &["5","6","7"], &[(0,1)])` (5 before 6), `seven` = the class of `7`, `pair = eg.add(PoLang::Pair(seven, inner))`.
  - `a_variable_bound_outside_constrains_the_tokens_inside`: `(pair ?c (po ... ?c ...))` matches once; with first child `8` instead of `7`, matches 0 times.
  - `the_order_of_the_node_is_respected`: `(po ... 5 ... 6 ...)` matches once, `(po ... 6 ... 5 ...)` matches 0 times.
  - `a_pattern_without_enough_elements_matches_nothing`: `(po ... 5 ... 6 ... 7 ... 8 ...)` matches 0 times.
  - `adjacent_ellipses_equal_one`: `(po ... ... 5 ...)` and `(po ... 5 ...)` give the same count.
  - `a_leading_token_must_be_available_first`: `(po 5 ...)` matches once (5 has no predecessor) and `(po 6 ...)` matches 0 times (6 comes after 5). This is the existing top-level `PoSearcher` rule, now nested.
- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry po_match::nested`. Expected: the matching tests FAIL (0 matches or a missing arm panic).
- [ ] **Step 3: Implement the arm.** *Learning-style step:* scaffold the arm and leave a single `TODO(human)` for Juan to write the per-node filter (about 8 lines): for each e-node `nn` of the class `i`, skip it unless its discriminant equals the template's, `get_po(&nn)` is `Some(po)`, and `nullify_app_ids(&nn)` has no slot occurrences (a node that binds slots is skipped, Global Constraints). The remainder (already scaffolded) calls `po_match_all(&tokens, &po.elements, &po.order, st.clone(), state_key, |p, e, s| ematch_impl(p, s.clone(), e.clone(), eg))` and collects each `result.state`. Also add the `vars` arm.
- [ ] **Step 4: Run** the Step 2 command, then `cargo test -p slotted-egraphs`. Expected: PASS, no existing fork test changed.
- [ ] **Step 5: Checkpoint.** Report to Juan: the spike (Tasks 1 and 2) is the point where approach A is confirmed or abandoned (spec 7b.1). Do not start Task 3 before he has seen it.
- [ ] **Step 6: Commit** (fork repo, only when Juan asks): `git add src tests && git commit -m "Match partial-order patterns nested in a pattern"`.

### Task 3: Use it from csearch-core and pin the behaviour

**Files:**
- Modify: `crates/csearch-core/src/codebase/pattern.rs` (`parse_pattern` calls `Pattern::parse_po(text, body_order_fn)`; `body_order` already has the needed type)
- Modify: `crates/csearch-core/src/rewrite/compile.rs` (`check_shape` and `slots` get an arm for `Pattern::Po`)
- Test: `crates/csearch-core/src/codebase/tests/nested_search.rs` (new; add `mod nested_search;` to `tests/mod.rs`) and `crates/csearch-core/src/rewrite/tests/compile.rs`

**Interfaces:**
- Consumes: Task 1's `Pattern::parse_po`, `Pattern::Po`; core's `body_order(&CSubset) -> Option<&PartialOrder>`, `CodeBase::search_expr(&self, &str) -> Result<Vec<Match>, SearchError>`, test helper `code_base(src)`.
- Produces: `search_expr` and `search_statements` accept `...` inside `(body …)`; the rule compiler rejects the variant with `RuleErrorKind::Shape("`...` inside a body is only supported in searches")`.

- [ ] **Step 1: Write the failing tests** in `nested_search.rs` (sources use the helpers in `tests/mod.rs`; `NESTED = "(if (gt ?v ?z) (body ... (assign ?t ?v) ...) ?e)"`):
  - `an_if_whose_body_holds_an_assignment_among_others_matches`: `"void f(int a, int c, int d) { if (a > 0) { d = 1; c = a; d = 2; } }"` → exactly 1 match, and `matches[0].spans[0].slice(src)` starts with `"if (a > 0)"`.
  - `an_if_without_that_assignment_does_not_match`: `"void f(int a, int c) { if (a > 0) { c = 1; } }"` → 0 matches.
  - `a_variable_shared_with_the_condition_must_agree`: `"void f(int a, int b, int c) { if (a > 0) { c = b; } }"` → 0 matches (`?v` is `a` in the condition and `b` in the body).
  - `bodies_nest`: `"void f(int a, int c, int d) { while (a > 0) { if (a > 1) { c = a; d = 2; } d = 3; } }"` with `(while ?w (body ... (if ?k (body ... (assign ?t ?v) ...) ?e) ...))` → 1 match; and on `"... while (a > 0) { if (a > 1) { c = a; d = 2; } } ..."` the pattern `(while ?w (body (if ?k (body ... (assign ?t ?v) ...) ?e)))` (outer positional, inner order) → 1 match.
  - `identical_bodies_in_two_functions_are_one_match_with_two_spans`: two copies of the first source under names `f` and `g` → 1 match, `spans.len() == 2`.
  - `an_empty_else_is_matched_by_an_ellipsis_body`: `"void f(int a, int c) { if (a > 0) { c = a; } }"` with `(if ?c ?b (body ...))` and with `(if ?c ?b (body ... ...))` → 1 match each.
  - `a_pattern_with_more_statements_than_the_body_matches_nothing`: `(if ?c (body ... (assign ?a ?b) ... (assign ?d ?e) ...) ?f)` against the one-assignment source → 0 matches.
  - `an_ellipsis_outside_a_body_is_a_pattern_error`: `search_expr("(add ... 1)")` and `search_expr("...")` are `Err(SearchError::Pattern(_))`.
  - `a_function_level_body_is_not_matched_yet`: on a function with parameters, `search_expr("(fn ?f (body ... ))")` returns 0 matches (pins the deferral, spec 7.1).
  - In `rewrite/tests/compile.rs`, using that file's `error_of` helper: `a_rule_side_with_an_ellipsis_is_a_pattern_error` for lhs `"(if ?c (body ... ?a ...) ?e)"` expects `RuleErrorKind::Pattern { .. }` (rules parse with plain `Pattern::parse`, so the variant never reaches `check_shape`).
- [ ] **Step 2: Run** `cargo test -p csearch-core nested_search`. Expected: FAIL (the `...` patterns are pattern errors today) and `cargo build -p csearch-core` fails on the missing `Pattern::Po` arms.
- [ ] **Step 3: Implement.** Add the two `compile.rs` arms (`check_shape` returns the `Shape` error above; `slots` returns an empty vec), and make `parse_pattern` call `Pattern::parse_po(text, body_order)`. Its existing guards (brackets, `:=`, balance) stay.
- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS, no existing test changed (spec test 7). Fix any test whose pattern text accidentally relied on `...` being an error.
- [ ] **Step 5: Smoke-test the CLI** by running the `csearch-cli` binary on `examples/c-samples/if-samples.c` with the pattern `(if ?c (body ... (assign ?t ?v) ...) ?e)` (flags as in `docs/superpowers/specs/2026-12-09-search-cli-design.md`). Expected: it prints the matching `if` lines and does not error.
- [ ] **Step 6: Commit** (main repo, only when Juan asks): `git add crates/csearch-core && git commit -m "Accept ellipses inside body patterns in searches"`.

---

## Self-review (run against the spec)

- Spec goals: `...` anywhere in a body (Tasks 1–2, tests `adjacent_ellipses_equal_one`, `bodies_nest`); shared variables (`a_variable_bound_outside…`, `a_variable_shared_with_the_condition…`); same semantics as top-level lists (`the_order_of_the_node_is_respected`, exact-cover test); additive/generic fork (Global Constraints).
- Non-goals respected: rhs and splice not touched; compile.rs only gets rejecting arms; `search_statements` and `PoSearcher` untouched.
- Spec acceptance tests 1–8 map to: 1 → `an_if_whose_body…`/`…without that assignment`; 2 → `a_variable_shared…`; 3 → `bodies_nest`; 4 → `identical_bodies…`; 5 → `an_ellipsis_outside_a_body…`; 6 → `a_rule_side_with_an_ellipsis…`; 7 → Task 3 Step 4; 8 → `a_variable_bound_outside_constrains…`.
- Spec 7b calls: abandon checkpoint (Task 1 Step 4, Task 2 Step 5), general `get_po` (variant carries a function pointer), `...` placements (Task 1 tests), round trip not required (only `Display` is tested), no performance target.
- **One refinement of spec 7b.1:** the two exhaustive `Pattern` matches in `csearch-core/src/rewrite/compile.rs` lie outside `slotted-egraphs/src/rewrite/`. They are known and planned (arms that reject the variant), so I treat them as expected, not as a cascade. Juan to confirm.
- Known limit pinned by a test: function-level bodies (`a_function_level_body_is_not_matched_yet`).
