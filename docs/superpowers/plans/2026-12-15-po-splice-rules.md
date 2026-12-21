# PO Splice Rules Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a JSON rule rewrite the statements of a body with token lists, including a splice token `?e*` that inserts the statements of a nested body, so `if (c) {return a;} else {return b;}` becomes `if (c) {return a;} return b;`.

**Architecture:** The fork gets a new applier (`PoSpliceApplier`, rhs-only `SpliceToken`) in its own file, next to but separate from `PoApplier`/`po_rewrite`. It builds the new body by remapping the matched body's order conservatively. `csearch-core` adds a `po` tag and lets `RuleSpec` sides be a string or a token array; `compile_rule` builds `PoSearcher` + `PoSpliceApplier` for token-list rules.

**Tech Stack:** Rust workspace (`slotted-egraphs` fork, `csearch-core`, `csearch-cli`, `csearch-py`), serde/serde_json.

**Spec:** `docs/superpowers/specs/2026-12-15-po-splice-rules-design.md` (read section 10: it revises sections 4 and 6).

## Global Constraints

- Splice token spelling is exactly `?name*` (whole token); a `*` inside a larger pattern is ordinary text. `...` stays the anonymous skip.
- A rule's `lhs` and `rhs` are both strings (today's rule) or both arrays of tokens; never mixed.
- Splice only when the spliced `Body` has empty `slots`; otherwise skip the match (lowering never produces one).
- Edge remapping may only add constraints, never drop a dependency. A cyclic remap skips the match.
- No rule conditions on token-list rules (`when` is rejected there); no `terminates` condition; stage 2 is not touched.
- `PoApplier`, `po_rewrite` and the existing `po_match` tests stay unchanged.
- Code rules from `~/.claude/CLAUDE.md`: docstrings say only what the item does; comments are at most 2 lines and only where the code is hard to follow; scratch files go in `.tmp/` under the session folder, never `/tmp`.
- Tests run with `cargo test -p <crate>`; fork tests are `cargo test -p slotted-egraphs --test entry po_match::splice`.

## Deviations From the Spec

Found while planning and recorded in spec section 10; **not yet confirmed by Juan**: (1) edges are remapped from the old order because no e-graph edge function exists; (2) a separate applier instead of a `PoToken::Splice` variant; (3) the `po` tag is how `csearch-core` selects the new searcher/applier.

## Review Focus

- A spliced body with zero statements (`else {}` or no else): the rule fires and adds nothing extra. Tested in Task 2.
- Matched elements that sandwich an unmatched one (the remap would be a cycle): match skipped, no panic. Tested in Task 1.
- `?e` bound to a class with no `Body` node (for example a number): match skipped, no panic. Tested in Task 2.
- The rule re-firing on its own output (the new `if` has an empty else, which splices nothing): saturation still ends `Saturated`. Tested in Task 5.
- A then-branch that is not a `return` is never rewritten (the lhs pins it). Tested in Task 5.
- A statement-search hit through a spliced body may report no span for the rebuilt `if`, since that node is a new class. Not testable without the span API; checked by hand in Task 5, Step 6.

---

### Task 1: Order remapping in the fork

**Files:**
- Create: `crates/slotted-egraphs/src/rewrite/po_splice.rs`
- Modify: `crates/slotted-egraphs/src/rewrite/mod.rs` (declare `mod po_splice;` and re-export its public items beside `po_rewrite`'s)
- Modify: `crates/slotted-egraphs/src/lang.rs` (add `PartialOrder::try_new`)
- Create: `crates/slotted-egraphs/tests/po_match/splice.rs`; Modify: `crates/slotted-egraphs/tests/po_match/mod.rs` (add `mod splice;`)

**Interfaces:**
- Produces:
  - `impl PartialOrder { pub fn try_new(elements: Vec<AppliedId>, edges: Vec<(usize, usize)>) -> Option<PartialOrder> }`: as `new`, but `None` on a cycle (still panics on an out-of-bounds index). `new` calls it and panics on `None`.
  - `pub struct Part { pub elements: Vec<AppliedId>, pub order: Vec<LineOrder> }`: one rhs token's expansion; `order` is that part's internal order over its own indices.
  - `pub fn splice_po(old: &PartialOrder, replaced: &[(Vec<usize>, Vec<Part>)]) -> Option<PartialOrder>`: each tuple is one segment: the old indices it matched, and the parts that replace them.

Semantics of `splice_po` (the decision this task carries):
- New element list: walk old indices ascending. An untouched index emits itself. The lowest matched index of a segment emits the segment's parts, concatenated in order. Other matched indices of that segment emit nothing.
- Edges, from `old.order` (already a transitive closure), for each edge `(a, b)`: map `a` and `b` to their new indices (a replaced index maps to every element of its segment's run) and add every pair, except when `a` and `b` are in the same segment.
- Inside a run: every element of an earlier part precedes every element of a later part; a part keeps its own `order`.
- Return `None` if the result has a cycle.

- [ ] **Step 1: Write the failing tests** in `tests/po_match/splice.rs`, using `add_po`/`po_nodes` style helpers from `mod.rs`. Build old orders with `PartialOrder::new` over elements added by `eg.add_expr(RecExpr::parse("5"))` etc. Tests:
  - `try_new_is_none_on_a_cycle`: edges `[(0,1),(1,0)]` give `None`; `[(0,1)]` gives `Some`.
  - `run_replaces_one_element_and_inherits_its_edges`: old `[A,B,C]`, edges `[(0,1),(1,2)]`; replace `[1]` by parts `[B']` and `[E1,E2]` (E's order `E1<E2`). Expect elements `[A,B',E1,E2,C]` and `order` containing exactly the closure of A<B'<E1<E2<C.
  - `unrelated_elements_stay_unordered`: old `[A,B,C]`, edges `[(1,2)]`; replace `[1]` by `[B']`,`[E]`. Expect no pair involving index 0, and `B'<E<C`.
  - `an_empty_run_deletes_the_matched_element`: replace `[1]` of `[A,B,C]` (edges `(0,1),(1,2)`) with no parts. Expect `[A,C]` with `A<C`.
  - `two_segments_replace_independently`: old `[A,B,C,D]` no edges; replace `[0]` by `[A']` and `[3]` by `[D1]`,`[D2]`. Expect `[A',B,C,D1,D2]` with `D1<D2` and no other pair.
  - `a_remap_that_would_be_cyclic_is_none`: old `[A,U,B]`, edges `[(0,1),(1,2)]`; one segment matching `[0,2]` replaced by `[X]`. Expect `None`.

- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry po_match::splice`. Expected: FAIL to compile (`splice_po`, `Part`, `try_new` undefined).

- [ ] **Step 3: Implement `try_new` in `lang.rs`** by moving the body of `new` into it, returning `None` where `new` panicked on a cycle; `new` becomes `try_new(..).expect("PartialOrder edges contain a cycle")` so its message and the existing cycle test stay valid.

- [ ] **Step 4: Implement `Part` and `splice_po` in `po_splice.rs`** as specified above. Build an `image: Vec<Vec<usize>>` (old index → new indices) first, then the edge list, then call `PartialOrder::try_new`.

- [ ] **Step 5: Run** the command from Step 2 plus `cargo test -p slotted-egraphs`. Expected: PASS, no existing test changed.

- [ ] **Step 6: Commit**

```bash
git add crates/slotted-egraphs
git commit -m "Add splice_po: conservative order remapping for rhs splices"
```

---

### Task 2: `PoSpliceApplier` and `po_splice_rewrite`

**Files:**
- Modify: `crates/slotted-egraphs/src/rewrite/po_splice.rs`, `crates/slotted-egraphs/src/rewrite/po_rewrite.rs` (make `PoMatch::complete_slotmap` `pub(super)`)
- Test: `crates/slotted-egraphs/tests/po_match/splice.rs`

**Interfaces:**
- Consumes: `splice_po`, `Part` (Task 1); `PoSearcher`, `PoMatch` (`po_rewrite.rs`); `pattern_subst`; `Subst = HashMap<String, AppliedId>`.
- Produces:
  - `pub enum SpliceToken<P> { Elem(P), Splice(String), Ellipsis }`
  - `pub struct PoSpliceApplier<L: Language> { pub rewrite: Vec<SpliceToken<Pattern<L>>>, pub mk_po: fn(PartialOrder) -> L, pub get_splice: fn(&L) -> Option<&PartialOrder> }`, implementing `Applier<L, N>` with `type Match = PoMatch`.
  - `pub fn po_splice_rewrite<L: Language + 'static, N: Analysis<L> + 'static>(lhs: &[&str], rhs: &[&str], get_po: fn(&L) -> Option<&PartialOrder>, mk_po: fn(PartialOrder) -> L) -> Rewrite<L, N>`: token strings are `"..."`, `"?name*"` (rhs only), or a `Pattern`; panics if the two sides have a different number of `...`, or an rhs segment is non-empty where its lhs segment is empty. `get_po` serves as `get_splice`.

Applier behaviour: split `m.assignment` into lhs segments by counting each segment's `Elem` tokens (the applier needs the lhs segment sizes: store them as `pub lhs_segments: Vec<usize>` on the applier, filled by `po_splice_rewrite`). For each match, old elements are mapped with `m.complete_slotmap(&class)` as `PoApplier::apply` does. An rhs `Elem` becomes a one-element `Part` via `pattern_subst(eg, p, &m.subst)`. A `Splice(name)` takes `m.subst[name]` and yields one `Part` per `get_splice` node of `eg.enodes_applied(..)` on it (its elements are already in pattern slot space); one new node is added per combination of choices, and a match with no `Body` node for a splice is skipped. Each result goes through `splice_po`; `None` skips. Add `eg.add(mk_po(po))` and union it with `class.apply_slotmap(&to_pattern)`, as `PoApplier::apply` does.

- [ ] **Step 1: Write the failing tests** in `splice.rs`, on `PoLang` with `Pair(AppliedId, AppliedId) = "pair"` as the "if" stand-in and a nested `Po` class as the "else body". Build `inner = add_po(eg, &["7","8"], &[(0,1)])`, `pair = eg.add(PoLang::Pair(one, inner))`, `outer = eg.add(PoLang::Po(PartialOrder::new(vec![pair, tail], vec![(0,1)])))`. Rule: `po_splice_rewrite(&["...", "(pair ?c ?e)", "..."], &["...", "(pair ?c 0)", "?e*", "..."], po_of, PoLang::Po)`. Tests:
  - `splice_flattens_the_bound_body`: after `apply_rewrites`, `outer` is equal to a PO over `[(pair 1 0), 7, 8, tail]` with order `(pair..)<7<8<tail`.
  - `splicing_an_empty_body_adds_only_the_rebuilt_element`: `inner` has no elements; result is `[(pair 1 0), tail]`.
  - `a_splice_bound_to_a_non_body_is_skipped`: `?e` bound to class `5`; no new PO node in `outer`'s class, no panic.
  - `a_body_with_bound_slots_is_not_spliced`: use a `get_po` override returning `None` for it (mirrors the csearch-core guard); no new node.
  - `mismatched_ellipsis_counts_panic` and `rhs_segment_without_lhs_anchor_panics` (`#[should_panic]`).

- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry po_match::splice`. Expected: new tests FAIL to compile.

- [ ] **Step 3: Implement** the items above in `po_splice.rs`; parse `?name*` with a suffix check (`token.strip_prefix('?')` then `strip_suffix('*')`, name non-empty and without `(`, `)` or whitespace).

- [ ] **Step 4: Run** the Step 2 command and `cargo test -p slotted-egraphs`. Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/slotted-egraphs
git commit -m "Add PoSpliceApplier and po_splice_rewrite"
```

---

### Task 3: Token-array sides in `RuleSpec`

**Files:**
- Modify: `crates/csearch-core/src/rewrite/spec.rs`, `crates/csearch-core/src/rewrite/compile.rs` (adapt to the new field types; behaviour for string sides unchanged), `crates/csearch-core/src/rewrite/mod.rs` (export `RuleSide`)
- Test: `crates/csearch-core/src/rewrite/tests/parsing.rs`

**Interfaces:**
- Produces:
  - `#[derive(Debug, Clone, PartialEq, Eq, Deserialize)] #[serde(untagged)] pub enum RuleSide { Pattern(String), Statements(Vec<String>) }`
  - `RuleSpec.lhs` and `RuleSpec.rhs` become `RuleSide`. `RuleSpec::new(name, &str, &str)` keeps its signature and builds `Pattern` sides. New `RuleSpec::statements(name: &str, lhs: &[&str], rhs: &[&str]) -> RuleSpec`.

- [ ] **Step 1: Write the failing tests** in `parsing.rs`:
  - `an_array_side_parses_as_statements`: JSON `[{"name":"r","lhs":["...","(if ?c ?t ?e)","..."],"rhs":["...","?e*","..."]}]` equals `vec![RuleSpec::statements("r", &["...","(if ?c ?t ?e)","..."], &["...","?e*","..."])]`.
  - `a_string_side_still_parses_as_a_pattern`: equals `RuleSpec::new(..)`.
  - `a_side_that_is_neither_is_a_format_error`: `"lhs": 5` gives `RuleErrorKind::Format`.

- [ ] **Step 2: Run** `cargo test -p csearch-core rewrite::tests::parsing`. Expected: FAIL to compile (`RuleSide`, `statements`).

- [ ] **Step 3: Implement** `RuleSide`, the field types and `statements`. In `compile_rule`, a `Statements` side is a `Shape` error ("token-list rules are not supported yet") until Task 4, so the workspace keeps compiling.

- [ ] **Step 4: Run** `cargo test -p csearch-core -p csearch-cli -p csearch-py`. Expected: PASS (Python goes through JSON, so it needs no change).

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "RuleSpec sides may be token arrays"
```

---

### Task 4: The `po` tag and compiling token-list rules

**Files:**
- Modify: `crates/csearch-core/src/rewrite/tags.rs`, `crates/csearch-core/src/rewrite/compile.rs`, `crates/csearch-core/src/codebase/pattern.rs` (make `parse_pattern` `pub(crate)`; map its `SearchError::Pattern(text)` to `RuleErrorKind::Pattern { side, detail: text }`)
- Create: `crates/csearch-core/src/rewrite/compile_statements.rs` (declare in `rewrite/mod.rs`)
- Modify: `crates/csearch-core/src/lang.rs` or `codebase/pattern.rs`: add `pub(crate) fn splice_order(node: &CSubset) -> Option<&PartialOrder>`: `Some` only for a `Body` with empty `slots`
- Test: `crates/csearch-core/src/rewrite/tests/compile.rs`

**Interfaces:**
- Consumes: `po_splice_rewrite`-style parts from Task 2 (`SpliceToken`, `PoSpliceApplier`), `body_order`, `RuleSide`.
- Produces:
  - `LhsTag::Po` and `RhsTag::Po`; `LHS_TAGS`/`RHS_TAGS` become `["pat", "po"]`. A `Statements` side defaults to tag `po`, a `Pattern` side to `pat`; an explicit tag that disagrees with the side's form is a `Shape` error.
  - `pub(super) fn compile_statement_rule(spec: &RuleSpec, lhs: &[String], rhs: &[String]) -> Result<Rule, RuleError>`, called by `compile_rule`.
  - `compile.rs`'s `check_shape`, `slots` and `variables` become `pub(super)` for reuse.

Checks in `compile_statement_rule` (each a `RuleError` naming the rule; use `Shape` unless noted):
1. Both sides must be `Statements`.
2. A `?name*` token on the lhs is rejected ("a splice is only allowed in the rhs").
3. The lhs needs at least one pattern token.
4. Same number of `...` on both sides, and an rhs segment is non-empty only if its lhs segment is.
5. Each pattern token passes `check_shape`; the rhs slot check and the `UnboundVariable` check from `compile_rule` apply to all rhs patterns and splice names.
6. A rule with `when` is rejected ("conditions are not supported on token-list rules").
Searcher: `PoSearcher { pattern, get_po: body_order }`; applier: `PoSpliceApplier { rewrite, mk_po: CSubset::Body wrapper with `slots: vec![]`, get_splice: splice_order, lhs_segments }`. The `mk_po` wrapper must be a plain `fn`: `fn body_of(order: PartialOrder) -> CSubset`.

- [ ] **Step 1: Write the failing tests** in `compile.rs` (using `error_of`/`named_r`):
  - `a_token_list_rule_compiles`: `RuleSpec::statements("r", &["...","(if ?c (body (return ?a)) ?e)","..."], &["...","(if ?c (body (return ?a)) (body))","?e*","..."])` is `Ok`.
  - one test per check 1 to 6, asserting the `Shape`/`UnboundVariable` kind (a splice of an unbound name gives `UnboundVariable("z")`).
  - `a_mismatched_explicit_tag_is_rejected`: `lhs_tag = Some("po")` on a `Pattern` side.
  - Update `an_unknown_tag_lists_the_known_ones` to expect `known: vec!["pat", "po"]`.
  - `splice_order_skips_a_body_with_slots` (unit test beside the function): a `Body` with one slot gives `None`; with none, `Some`.

- [ ] **Step 2: Run** `cargo test -p csearch-core rewrite::tests::compile`. Expected: FAIL (compile or assertion).

- [ ] **Step 3: Implement** the items above. Token handling: `...` is `Ellipsis`; a token that is exactly `?name*` (see Task 2's suffix rule) is `Splice(name)`; anything else goes through `parse_pattern`.

- [ ] **Step 4: Run** `cargo test -p csearch-core`. Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "Compile token-list rules with the po tag"
```

---

### Task 5: End-to-end acceptance and example rules

**Files:**
- Create: `crates/csearch-core/src/codebase/tests/splice_rules.rs`; Modify: `crates/csearch-core/src/codebase/tests/mod.rs` (add `mod splice_rules;`)
- Create: `examples/rules-splice.json`

**Interfaces:**
- Consumes: `code_base`, `CodeBase::add_rules`, `CodeBase::saturate(&SaturationLimits::default())`, `statements(src, tokens)`-style counting via `search_statements`, `RuleSpec::statements`.

The rule (also the content of `examples/rules-splice.json`, as a JSON array of one object):
`name` `drop-else`; `lhs` `["...", "(if ?c (body (return ?a)) ?e)", "..."]`; `rhs` `["...", "(if ?c (body (return ?a)) (body))", "?e*", "..."]`.

Inputs (each a function `int f(int x, int y) {...}` whose if tests `x + y > 20`): (1) single-return else; (2) a statement before the `if`; (3) a statement after the `if` (so the else is not the last statement of the body); (4) a multi-statement else ending in `return`; (5) an else-if chain, `else if (y) {return 2;} else {return 3;}`. The flat query for input 1 is `["...", "(if ?c (body (return ?a)) (body))", "(return ?b)"]`; derive the others the same way (rebuilt `if` with an empty else, then the else's statements as siblings, in order; for input 5 the sibling is the inner `if`).

- [ ] **Step 1: Write the failing tests** (a spec section 8 mapping):
  - `flat_form_appears_only_after_saturation` for each of the five inputs: 0 matches before `saturate`, exactly 1 after.
  - `the_original_form_still_matches_after_saturation`: the original `if`/`else` query (`(if ?c (body (return ?a)) (body (return ?b)))`) still matches once.
  - `a_then_branch_that_is_not_a_return_is_not_rewritten`: then-branch `{ x = 1; }`; the flat query is still 0 after saturating.
  - `an_else_that_declares_a_variable_is_spliced`: else `{ int z; z = 2; return z; }`; the flat query for its three statements matches 1 after saturating.
  - `saturation_with_the_rule_reaches_saturated`: `report.stop_reason == StopReason::Saturated` on input 1.
  - `a_rule_file_with_arrays_loads`: `add_rules_json` on the JSON text of `examples/rules-splice.json` (read it with `include_str!` relative to the crate) gives `rule_count() == 1`.
  If a count differs from the spec's, stop and report it; do not adjust the expectation.

- [ ] **Step 2: Run** `cargo test -p csearch-core codebase::tests::splice_rules`. Expected: FAIL (file missing / assertions).

- [ ] **Step 3: Add** `examples/rules-splice.json` and the test module; fix only genuine defects the tests expose in Tasks 1 to 4.

- [ ] **Step 4: Run** `cargo test --workspace`. Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates examples/rules-splice.json
git commit -m "Acceptance tests and example rule for else-splicing"
```

- [ ] **Step 6: Check spans by hand** (the one Review Focus item with no test). Write a C file with input 1 under `.tmp/`, then run `cargo run -p csearch-cli -- .tmp/input1.c --rules examples/rules-splice.json --stmts "..." "(if ?c (body (return ?a)) (body))" "(return ?b)"`. Record in the PR description whether the hit reports a source span.

---

## Self-Review

- **Spec coverage:** sections 4 (JSON form, left side, right side, compile-time checks), 6 (all four decisions, edges revised in section 10), 7 (scoping guard, multiplicity noted, soundness stays with the author) and 8 (tests 1 to 5: Task 5, and the fork test in Tasks 1 and 2) each map to a task. Level 2 and the non-goals (section 5, 9) have no task by design.
- **Type consistency:** `Part`, `splice_po`, `SpliceToken`, `PoSpliceApplier` (with `lhs_segments`), `po_splice_rewrite`, `RuleSide`, `RuleSpec::statements`, `splice_order`, `body_of` are defined once and used with the same names later.
- **Proportion:** the plan states decisions (semantics of the remap, applier behaviour, compile checks); test bodies and function bodies are left to the implementer.
