# Switch to if/else chain Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `switch` over an identifier whose cases each end in `break` becomes an `if`/`else if`/`else` chain, by a Rust step of the source-rewrite stage, so `print_example02` stops failing on `Unsupported Switch`.

**Architecture:** A new module `source_rewrite/switch.rs` finds eligible `switch_statement` nodes with tree-sitter (through ast-grep's `Node`), builds each replacement as text plus `CopySegment`s, and returns `PendingEdit`s. `mod.rs` runs it to a fixed point with the same round loop as the rule phases, after the brace phase and before `continue_gets_step`. `expand.rs` and the translator are untouched.

**Tech Stack:** Rust (`csearch-core`), `ast_grep_core` / `ast_grep_language` (already used by `source_rewrite/mod.rs`).

**Spec:** `docs/superpowers/specs/2026-12-30-switch-peeling-design.md`

## Global Constraints

- No change to `source_rewrite/expand.rs` or `crates/csearch-core/src/translate/` (spec "Design").
- Eligible switch, all or nothing: condition is an identifier; labels are `case V` with `V` a `number_literal`, `char_literal` or `identifier`, or `default`; every group but the last ends in `break;`; `default` not stacked with `case` labels; no `break` in a body that targets this switch (none outside a nested `for_statement`, `while_statement`, `do_statement`, `switch_statement`); no preprocessor directive in the body; no syntax error; at least one group.
- Result: groups in source order, `default` moved last; `E == V` joined by `||` for stacked labels; `B` is the group's statements without the trailing `break;`, copied as one text range.
- Spans: `E`, each `V` and each `B` are one `CopySegment` each; everything else is synthesized.
- A switch that is not eligible is left byte-identical.
- Code comments are at most 2 lines; docstrings say what, not why.
- Scratch files go in `.tmp/` in the repo, not `/tmp`.

## Review Focus

- A `break` under an `if` in a case (`case 1: if (c) break; g(); break;`): the switch is left alone. A `break` inside a loop in a case does not block it.
- A `continue` in a case of a switch inside a `for`: the loop still gets its step (existing test `a_continue_in_a_switch_inside_a_for_gets_the_step`).
- A switch nested in a case body, and a switch in an unbraced `if` body: both are rewritten.
- A case body that declares a variable (`case 1: { int y = 0; g(y); break; }` and unbraced `case 1: int y = 0; ...`): the chain's `{ B }` scopes it, which must still lower.
- An empty switch, a comment between cases, `case -1:` and a `default` stacked with a case: no crash, switch left alone (a comment between cases is copied or dropped, never breaks the tree).

---

### Task 1: The step, wired in, for the simplest switch

**Files:**
- Create: `crates/csearch-core/src/source_rewrite/switch.rs`
- Modify: `crates/csearch-core/src/source_rewrite/mod.rs` (declare `mod switch;`, generalize `run_phase`, call the step after phase 0)
- Test: `crates/csearch-core/src/source_rewrite/switch.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: `PendingEdit { start, end, text, copies }`, `apply`, `MAX_ROUNDS`, `touches_error` in `mod.rs`; `CopySegment { new_start, new_end, old_start }`.
- Produces: `pub(super) fn find_switch_edits(text: &str) -> Vec<PendingEdit>`; in `mod.rs`, `fn run_rounds(src: &str, find: impl Fn(&str) -> Vec<PendingEdit>) -> (String, SpanMap, bool)` (the body of today's `run_phase`, with `find_edits(&text, rules)` replaced by `find(&text)`), and `run_phase(src, rules)` calling it. `rewrite_source` runs phase 0 (`BRACE_BODIES`, `FOR_DEFAULTS`), then `run_rounds(&out.text, switch::find_switch_edits)`, then the remaining phases, folding `text`, `map` and the fixed-point flag as for every phase.

- [ ] **Step 1: Write the failing tests** in `switch.rs`, using a helper `fn rewritten(src: &str) -> String { crate::source_rewrite::rewrite_source(src).text }` and `fn squash(s: &str) -> String` (every whitespace run becomes one space):
  - `a_break_terminated_switch_with_default_becomes_an_if_chain`: `int f(int a) { switch (a) { case 1: g(); break; case 2: h(); break; default: k(); break; } return 0; }` squashes to contain `if (a == 1) { g(); } else if (a == 2) { h(); } else { k(); }` and no `switch`.
  - `a_copied_body_maps_back_exactly`: for the same source, `out.map.to_original(span_of(&out.text, "g();")).slice(src) == "g();"`, and the same for `"k();"`; `span_of(&out.text, "if (")` maps to the whole `switch (a) { ... }` text.
  - `switch_on_a_non_identifier_is_left_alone`: `switch (a++) { case 1: g(); break; }` — the text from `switch` to its closing brace is unchanged by `rewrite_source`.

- [ ] **Step 2: Run** `cargo test -p csearch-core source_rewrite::switch` — Expected: FAIL (`switch` module/function not defined, then the assertions fail).

- [ ] **Step 3: Implement** `find_switch_edits` in `switch.rs`: parse with `SupportLang::C.ast_grep(text)`, walk `root.root().dfs()` for `switch_statement` nodes, skip any where `super::touches_error` holds, and for each eligible one (private `fn plan(node: &Node<StrDoc<SupportLang>>) -> Option<Vec<Group>>` with `struct Group { labels: Vec<Label>, body: Range<usize>, is_default: bool }`) push one `PendingEdit` over the node's range; `run_phase`'s existing sort-outermost-first logic keeps edits disjoint. Build the text by hand: for each non-default group `if (` / `else if (` + labels joined by ` || ` as `E == V` + `) { ` + body + ` }`; the default group as ` else { body }` (or `{ body }` when it is the only group). Record a `CopySegment` for every `E`, `V` and body copied. In this task only the single-label, `default`-last, every-group-has-`break;` shape needs to work; `plan` returns `None` for everything else, so every other switch is left alone. Do the `mod.rs` refactor described in Interfaces.

- [ ] **Step 4: Run** `cargo test -p csearch-core source_rewrite` — Expected: the three new tests PASS and every existing `source_rewrite` test still PASSES (read the totals).

- [ ] **Step 5: Commit** `switch.rs` and `mod.rs`.

---

### Task 2: Every supported shape

**Files:**
- Modify: `crates/csearch-core/src/source_rewrite/switch.rs`
- Test: same file

**Interfaces:**
- Consumes: `Group`, `plan`, the text builder from Task 1.
- Produces: `plan` accepts stacked labels, `default` anywhere, no `default`, a last group without `break;`, and a lone `default`.

- [ ] **Step 1: Write the failing tests** (each one a separate `#[test]`, squashed assertions):
  - `stacked_labels_become_one_condition`: `case 1: case 2: g(); break; default: h(); break;` contains `if (a == 1 || a == 2) { g(); } else { h(); }`; with three labels contains `a == 1 || a == 2 || a == 3`.
  - `default_in_the_middle_moves_last`: `case 1: g(); break; default: h(); break; case 2: k(); break;` contains `if (a == 1) { g(); } else if (a == 2) { k(); } else { h(); }`.
  - `a_switch_without_default_has_no_final_else`: `case 1: g(); break; case 2: h(); break;` contains `if (a == 1) { g(); } else if (a == 2) { h(); }` and no `else {`.
  - `the_last_group_may_omit_its_break`: `case 1: g(); break; case 2: h();` contains `else if (a == 2) { h(); }`.
  - `a_lone_default_becomes_a_block`: `switch (a) { default: g(); break; }` and the no-`break` form both contain `{ g(); }` and no `switch`.
  - `char_and_enum_labels_are_conditions`: `case 'x': g(); break; case K: h(); break;` contains `a == 'x'` and `a == K`.
  - `a_case_with_only_a_break_gets_an_empty_block`: `case 1: break; default: g(); break;` contains `if (a == 1) { }`.

- [ ] **Step 2: Run** `cargo test -p csearch-core source_rewrite::switch` — Expected: the seven new tests FAIL (the switch is still there), Task 1's tests PASS.

- [ ] **Step 3: Implement** the wider `plan`: collect `case_statement` children of the body into groups (a `case_statement` whose body, the nodes after its `:`, is empty and that is followed by another `case_statement` joins that group); a group's body range runs from its first statement to its last, minus a trailing `break_statement`; the `default` group is placed last when building the text. Keep all eligibility rules from Global Constraints except the two guards of Task 3.

- [ ] **Step 4: Run** `cargo test -p csearch-core source_rewrite` — Expected: all PASS.

- [ ] **Step 5: Commit.**

---

### Task 3: Guards, left-alone shapes and nesting

**Files:**
- Modify: `crates/csearch-core/src/source_rewrite/switch.rs`
- Test: same file

**Interfaces:**
- Consumes: `plan` from Task 2.
- Produces: `plan` returns `None` for every ineligible shape; nested switches are rewritten over rounds.

- [ ] **Step 1: Write the failing tests**:
  - `a_break_under_an_if_leaves_the_switch`: `case 1: if (c) break; g(); break;` — `rewrite_source` output still contains `switch (a)` (the brace phase turns it into `if (c) { break; }`; the assertion is on `switch`).
  - `a_break_inside_a_nested_loop_does_not_block`: `case 1: while (c) { break; } g(); break;` — no `switch` left.
  - `ineligible_shapes_are_left_byte_identical`: a table of sources, each asserted `rewritten(src) == src` over the switch text: fallthrough (`case 1: g(); case 2: h(); break;`), `case A+1:`, `case -1:`, `case (1):`, a `default` stacked with a case (`case 1: default: g(); break;`), an empty switch (`switch (a) { }`), a `#if` inside the body.
  - `a_nested_switch_is_rewritten`: a `case 1:` body holding `switch (b) { case 2: g(); break; }` — no `switch` left, and `if (b == 2)` present.
  - `a_switch_in_an_unbraced_if_is_rewritten`: `if (c) switch (a) { case 1: g(); break; }` — no `switch` left.
  - `a_comment_between_cases_does_not_break_the_chain`: a `/* x */` between two groups — output has no `switch` and the result re-parses without error (`rewrite_source(&out).text == out`).

- [ ] **Step 2: Run** `cargo test -p csearch-core source_rewrite::switch` — Expected: `a_break_under_an_if_leaves_the_switch` and the left-alone table may already pass (Task 1–2 are strict); the nested, unbraced-`if` and comment tests FAIL if not yet handled. Record which failed. Any test that passes before its code exists is a finding about the test: tighten it.

- [ ] **Step 3: Implement** the `break` guard (`fn has_own_break(body: &Node) -> bool`: any `break_statement` under the body whose nearest enclosing `for_statement`, `while_statement`, `do_statement` or `switch_statement` is the switch itself), the preprocessor guard (any child kind starting with `preproc`), and comment handling (comments between groups are skipped, comments inside a body range are copied with it). Nesting needs no code: the nested switch is copied as text and found next round.

- [ ] **Step 4: Run** `cargo test -p csearch-core source_rewrite` — Expected: all PASS, including `a_continue_in_a_switch_inside_a_for_gets_the_step` and `every_input_reaches_a_fixed_point`.

- [ ] **Step 5: Commit.**

---

### Task 4: Contract tests, corpus, ADR

**Files:**
- Modify: `crates/csearch-core/tests/golden/cases.txt` (append `//// switch-NN` cases), `crates/csearch-core/tests/golden/expected.txt` (regenerated)
- Create: `docs/adr/0005-switch-is-rewritten-by-a-rust-pass.md`
- Modify: `docs/notes/rules-and-patterns-guide.md` (one line in section 6 with the corpus result)

**Interfaces:**
- Consumes: `golden_cases()` feeds `inputs()` in `source_rewrite/mod.rs`, so `rewrite_source_is_idempotent`, `every_input_reaches_a_fixed_point` and `rewrite_source_never_introduces_unsupported` cover the new cases with no code change.

- [ ] **Step 1: Append golden cases** to `cases.txt`: stacked labels, `default` in the middle, last case without `break`, a lone `default`, a `switch` inside a `for` with a `continue` in a case, a nested switch, a `break` under an `if` (stays a switch), a fallthrough (stays a switch). Keep the `>= 60` cases assertion in `golden.rs` true.

- [ ] **Step 2: Run** `cargo test -p csearch-core source_rewrite` — Expected: PASS (the three contract tests now run over the new inputs). Then `UPDATE_GOLDEN=1 cargo test -p csearch-core --test golden`; read the `expected.txt` diff (new cases only; every existing case unchanged) and run `cargo test -p csearch-core` — Expected: all PASS. Confirm the lowering accepts the `{ { B } }` of a lone `default` inside an `else` with no `Unsupported`; if not, stop and tell Juan.

- [ ] **Step 3: Corpus run.** Rebuild the native module (`cargo build --release -p csearch-py`, copy over `_native.abi3.so`, per the guide section 7), run every spec under `corpus/` with `python -m csearch --spec`, and record `corpus/eqClass08/print__print_example02.yml` and that the other specs' counts are unchanged from a run on `main` with the same build. Search the output for `has overflowed|SIGABRT`. If `print_example02` still fails, report the exact error to Juan before changing anything (a likely cause is `else { if ... }` against the pattern's `else if`; flattening is outside the spec).

- [ ] **Step 4: Write ADR 0005** in the format of ADR 0003: Status accepted, Date 2026-12-30, Design and Plan links, Context (switch lowers to `Unsupported`; rules cannot map over the case list; probe findings), Decision (a Rust step in the source-rewrite stage, with the eligibility rules and what is not handled), a section "Why this is an exception to ADR 0003" (what ADR 0003 requires; why switch cannot meet it: the rule patterns `$$$B break;` and `$FIRST $$$REST` do not parse, a rule cannot map over the case list, the rules-only decomposition needs about nine rules and two phases and a dead-copy trick; and what keeps the exception narrow: one pass, one construct, still on the C text, still recorded in the `SpanMap`, and ADR 0003 stays in force for every other rewrite), Consequences. Add the corpus line to the guide's section 6, then commit with the message `Switch rewrite (ADR 0005)`.
