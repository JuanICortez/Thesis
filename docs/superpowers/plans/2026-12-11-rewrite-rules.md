# Rewrite Rules Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Load user rewrite rules (a `RuleSpec` struct: name, lhs and rhs pattern strings, optional tags, optional condition; read from JSON for files) into a `CodeBase`, saturate the whole e-graph once under limits, and expose it in `csearch-cli` (`--rules`), so `(add ?a ?b)` finds code written as `x * 2`.

**Architecture:** A rule is always a fork `Searcher` for the lhs and an `Applier` for the rhs, joined with `Rewrite::from_parts`. Each side may carry a tag (`pat`) that picks which Searcher/Applier to build; no tag means `pat`. A rule is plain data (`RuleSpec`), so csearch has no parser of its own: the fork parses each pattern string, and `serde_json` reads rule files (decided 2026-12-12, replacing an S-expression `(rule ..)` text format). csearch keeps a small tag table, so a new kind of Searcher or Applier is one table entry and the text format does not change. The fork gets one generic, upstreamable fix (a non-panicking `Pattern::parse` and an exported `ParseError`); conditions need no fork hook because `ConditionalApplier` already takes any `Fn(&Subst, &EGraph) -> bool`. csearch-core gains a `rewrite/` module (the `RuleSpec` type, validate and compile it, a tag table, a condition vocabulary) and two `CodeBase` files (`rules.rs`, `saturate.rs`).

**Tech Stack:** Rust 2021, the vendored `slotted-egraphs` fork (its own git repo at `crates/slotted-egraphs`), `serde` + `serde_json` (new, `csearch-core`), `csearch-core`, `csearch-cli` (clap 4).

**Spec:** `docs/superpowers/specs/2026-12-10-roadmap-design.md`, section "1. Rewrite rules" and "Behaviour pinned after the builder check".

## Global Constraints

- Fork changes stay small and generic; nothing C- or csearch-specific (`nonzero`, `const`, the tag table) goes in the fork.
- Rust accepts only lower forms in the pattern strings (`CSubset` node names, `?x`); no `_`, `...` or YAML here. Python builds `RuleSpec`s (or the equivalent JSON); there is no rule-text syntax.
- A tag is a name (`pat`); a leading `@` is tolerated and stripped. Only `pat` exists now (decided 2026-12-12: no `multi`, no `seq`); an unknown tag is an error that lists the known ones.
- Rule file = a JSON array of rule objects: `{"name", "lhs", "rhs", "lhs_tag"?, "rhs_tag"?, "when"?: {"condition", "args"}}`. Unknown fields are an error. Condition args are variable names with or without the `?`.
- A bad rule never panics: it returns an error that names the rule. An unsound rule found at saturation is caught (decided 2026-12-11) and reported.
- Rule names are non-empty and unique (a duplicate is an error, also across `add_rules` calls); `?x` is scoped to its rule.
- Validation happens at load, before any saturation; `add_rules` is all-or-nothing.
- A limit stop leaves a usable graph; the CLI warns on stderr and exits 0.
- Out of scope: the `const_folding` flag and the "`nonzero`/`const` with folding off is an error" check (item 2), statement-sequence rules, `MultiSearcher`, the `distinct` and `slot-free` conditions, rule scheduler.
- User rules: docstrings say only what a function does; comments are at most 2 lines; temp files go in `.tmp/`, not `/tmp`.
- Commits happen only when Juan asks; fork commits go in `crates/slotted-egraphs`'s own repo (`git -C crates/slotted-egraphs ...`).

## Review Focus

- A rule whose `lhs` is a bare variable (`lhs = "?a"`) is an error, not a hang. (Task 3)
- Wrong arity (`(add ?a)`) is an error, not a rule that silently never matches; a substitution (`[x := t]`) in a side is an error. (Task 3)
- An unknown tag is an error and `pat` behaves exactly like no tag; an unknown JSON field or malformed JSON is an error, not ignored. (Tasks 2, 3, 4)
- A rhs that is a bare number (`lhs = "(mul ?a 0)"`, `rhs = "0"`) loads and fires. (Task 5)
- An unsound rule (`(add ?a ?b) => ?a` on `1 + 2`) returns an error from `saturate`, never aborts. (Task 5)
- One bad rule in a list adds none of them; a duplicate name across two calls is rejected; an empty JSON array is zero rules; an empty rule name is rejected. (Task 4)

---

### Task 1: Fork — non-panicking parse, exported `ParseError`

**Files:**
- Modify: `crates/slotted-egraphs/src/parse.rs` (`parse_pattern`, `parse_pattern_nosubst`: every `tok[0]` becomes `tok.get(0)`; add `ParseError::UnexpectedEnd`)
- Modify: `crates/slotted-egraphs/src/lib.rs` (`pub(crate) use parse::*;` becomes `pub use parse::*;`, keeping `Token`/`ParseError` reachable)
- Test: `crates/slotted-egraphs/tests/misc/` (new `parse_errors.rs`, registered in that `mod.rs`)

**Interfaces:**
- Produces: `slotted_egraphs::ParseError` (public, with a new `UnexpectedEnd` variant); `Pattern::<L>::parse(&str) -> Result<Pattern<L>, ParseError>` that returns `Err` and never panics on any input.

- [ ] **Step 1: Write the failing test** `truncated_patterns_are_errors_not_panics` using the `Arith` language from `tests/arith`: for each of `""`, `"(add"`, `"(add ?a"`, `"(add ?a ?b"`, `"?a["`, `"(add ?a ?b)[?x"`, `"(add ?a ?b)[?x :="`, `"(add ?a ?b)[?x := ?y"` assert `Pattern::<Arith>::parse(text).is_err()`. Add `parse_errors_can_be_named_outside_the_crate`: `matches!(Pattern::<Arith>::parse("("), Err(slotted_egraphs::ParseError::UnexpectedEnd))`.
- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry parse_errors` — Expected: FAIL (index-out-of-bounds panic, or `ParseError` private).
- [ ] **Step 3: Implement** the changes above; a missing token yields `ParseError::UnexpectedEnd`.
- [ ] **Step 4: Run** `cargo test -p slotted-egraphs` — Expected: PASS (existing tests unaffected).
- [ ] **Step 5: Commit** in the fork repo: `fix: Pattern::parse returns UnexpectedEnd instead of panicking`.

### Task 2: `RuleSpec` and `RuleError` (done once, then reworked 2026-12-12)

**Files:**
- Delete: `crates/csearch-core/src/rewrite.rs` (one-line stub); `crates/csearch-core/src/lib.rs` keeps `pub mod rewrite;`
- Modify: `crates/csearch-core/Cargo.toml` (add `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`)
- Create: `crates/csearch-core/src/rewrite/mod.rs`, `error.rs`, `spec.rs`
- Test: unit tests in `spec.rs`

**Interfaces:**
- Produces in `error.rs`:
  `pub struct RuleError { pub rule: Option<String>, pub kind: RuleErrorKind }` with `Display` that starts "rule `<name>`: " when `rule` is set;
  `pub enum RuleErrorKind { Io(String), Format(String), UnknownTag { side: Side, tag: String, known: Vec<&'static str> }, Pattern { side: Side, detail: String }, Shape(String), UnboundVariable(String), UnknownCondition(String), ConditionArity { condition: String, expected: usize, found: usize }, Duplicate }` and `pub enum Side { Lhs, Rhs }`.
- Produces in `spec.rs`: `pub struct RuleSpec { pub name: String, pub lhs: String, pub rhs: String, pub lhs_tag: Option<String>, pub rhs_tag: Option<String>, pub when: Option<When> }` and `pub struct When { pub condition: String, pub args: Vec<String> }`, both `Clone + Debug + PartialEq + Deserialize` with `#[serde(deny_unknown_fields)]`, the optional fields defaulting to `None`; `RuleSpec::new(name, lhs, rhs) -> RuleSpec` (no tags, no condition); `pub fn parse_rules_json(text: &str) -> Result<Vec<RuleSpec>, RuleError>` (a JSON array; any serde failure is `Format`, with the rule's name unknown).

- [ ] **Step 1: Write the failing tests** in `spec.rs`: `a_minimal_rule_parses_from_json` (`[{"name":"mul-two","lhs":"(mul ?a 2)","rhs":"(add ?a ?a)"}]` gives one spec equal to `RuleSpec::new(..)`); `tags_and_a_condition_parse` (all optional fields present); `an_empty_array_is_zero_rules`; `an_unknown_field_is_a_format_error` (`"lhs_tags"`); `a_missing_field_is_a_format_error` (no `rhs`); `malformed_json_is_a_format_error`; `a_non_array_is_a_format_error`.
- [ ] **Step 2: Run** `cargo test -p csearch-core rewrite::spec` — Expected: FAIL.
- [ ] **Step 3: Implement** the types and `parse_rules_json` with `serde_json::from_str`.
- [ ] **Step 4: Run** `cargo test -p csearch-core rewrite::spec` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): RuleSpec and rule errors`.

### Task 3: Compile and validate a rule

**Files:**
- Create: `crates/csearch-core/src/rewrite/compile.rs`, `tags.rs`, `conditions.rs`
- Modify: `crates/csearch-core/src/rewrite/mod.rs` (declare the modules)
- Test: unit tests in `compile.rs`

**Interfaces:**
- Consumes: `RuleSpec`, `RuleError` (Task 2), `Pattern::parse` (Task 1), fork `Rewrite::from_parts`, `PatternApplier`, `ConditionalApplier`, `Searcher::vars`.
- Produces: `pub(crate) fn compile_rule(spec: &RuleSpec) -> Result<Rewrite<CSubset, CAnalysis>, RuleError>` (an empty `name` is `Format`);
  in `tags.rs`: `pub(super) enum LhsTag { Pat }`, `pub(super) enum RhsTag { Pat }` and `pub(super) fn lhs_tag(tag: Option<&str>) -> Result<LhsTag, RuleErrorKind>` / `rhs_tag(..)` (`None` and `"pat"` give `Pat`, a leading `@` is stripped; anything else is `UnknownTag` with `known: vec!["pat"]`). A pairing check between the two tags (the match types must agree) is added with the first tag whose match type is not `Subst`; not now.
  in `conditions.rs`: `pub(super) fn condition(name: &str, args: &[String]) -> Result<Box<dyn Fn(&Subst, &EGraph<CSubset, CAnalysis>) -> bool>, RuleErrorKind>` — vocabulary `nonzero ?x` (the class of `?x` has a known constant and it is not 0) and `const ?x` (a known constant); anything else is `UnknownCondition`, a wrong argument count is `ConditionArity`. Args are variable names; a leading `?` is stripped before use.

**Learning-style note:** Juan wrote `condition` (done 2026-12-12).

- [ ] **Step 1: Write the failing tests** in `compile.rs`, each building a `RuleSpec` and asserting the `RuleErrorKind`, with the rule's name in the error: `a_good_rule_compiles`; `an_explicit_pat_tag_compiles_like_no_tag` (also with `"@pat"`); `an_unknown_tag_lists_the_known_ones`; `an_empty_name_is_a_format_error`; `a_bad_pattern_names_the_side` (an unknown node `(frobnicate ?a)`); `a_rhs_variable_missing_from_the_lhs_is_unbound`; `a_condition_variable_missing_from_the_lhs_is_unbound` (and `?`-prefixed args work); `an_unknown_condition_is_rejected`; `a_condition_with_the_wrong_arity_is_rejected`; `a_bare_variable_lhs_is_a_shape_error`; `too_few_children_is_a_pattern_error`; `too_many_children_is_a_shape_error`; `a_substitution_in_a_side_is_a_shape_error`.
- [ ] **Step 2: Run** `cargo test -p csearch-core rewrite::compile` — Expected: FAIL.
- [ ] **Step 3: Implement** `compile_rule`: resolve both tags; parse both sides with `Pattern::parse` (map `ParseError` to `Pattern { side, detail: format!("{e:?}") }`); reject a bare-variable lhs, `Subst` nodes, and any `ENode` with more children than `node.applied_id_occurrences().len()`; use `Searcher::vars` for the variable sets and check rhs and condition variables are a subset of lhs variables; build the closure with `condition` (no `when` means `|_, _| true`); return `Rewrite::from_parts(lhs_pattern, ConditionalApplier { applier: PatternApplier { lhs, rhs, rule_name }, cond })`.
- [ ] **Step 4: Run** `cargo test -p csearch-core rewrite::` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): validate and compile rewrite rules`.

### Task 4: `CodeBase::add_rules`

**Files:**
- Create: `crates/csearch-core/src/codebase/rules.rs`
- Modify: `crates/csearch-core/src/codebase/mod.rs` (`mod rules;`; `CodeBase` gains `rules: Vec<Rewrite<CSubset, CAnalysis>>` and `rule_names: Vec<String>`, both empty in `load`; re-export `RuleError`, `RuleSpec`, `When`)
- Test: `crates/csearch-core/src/codebase/tests/rules.rs` (registered in `tests/mod.rs`)

**Interfaces:**
- Consumes: `parse_rules_json`, `compile_rule`.
- Produces on `CodeBase`: `pub fn add_rules(&mut self, rules: &[RuleSpec]) -> Result<(), RuleError>` (all-or-nothing; a name already present or repeated in the list is `Duplicate`); `pub fn add_rules_json(&mut self, text: &str) -> Result<(), RuleError>` (a JSON array of rules, via `parse_rules_json`); `pub fn add_rules_file(&mut self, path: &std::path::Path) -> Result<(), RuleError>` (reads the file, `Io` on failure, then `add_rules_json`); `pub fn rule_count(&self) -> usize`.

- [ ] **Step 1: Write the failing tests** using the module's `code_base(src)` helper: `rules_add_up_across_calls` (`rule_count()` is 1 then 2); `one_bad_rule_adds_none` (a good rule followed by one with an unbound variable returns `Err` and `rule_count() == 0`); `a_duplicate_name_across_calls_is_rejected` and `a_duplicate_name_inside_one_list_is_rejected` (both `Duplicate`, error names the rule); `an_empty_array_is_zero_rules`; `bad_json_adds_none`; `a_missing_file_is_an_io_error` (`rule: None`); `a_rule_file_loads` (write the JSON file under `.tmp/` in the test's working directory).
- [ ] **Step 2: Run** `cargo test -p csearch-core codebase::tests::rules` — Expected: FAIL.
- [ ] **Step 3: Implement** the four methods; compile every rule first, push to `self` only when all succeeded.
- [ ] **Step 4: Run** `cargo test -p csearch-core` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): load rewrite rules into a CodeBase`.

### Task 5: `CodeBase::saturate`

**Files:**
- Create: `crates/csearch-core/src/codebase/saturate.rs`
- Modify: `crates/csearch-core/src/codebase/mod.rs` (`mod saturate;`; re-exports); `crates/csearch-core/src/codebase/pattern.rs` (add `SearchError::Unusable`)
- Test: `crates/csearch-core/src/codebase/tests/saturate.rs`

**Interfaces:**
- Consumes: `CodeBase.rules` (Task 4); fork `Runner`, `Report`, `StopReason`.
- Produces: `pub struct SaturationLimits { pub node_limit: usize, pub iter_limit: usize, pub time_limit: std::time::Duration }` with `Default` of 100_000 nodes, 30 iterations, 60 s (my choice; adjust if Juan prefers); `pub enum SaturateError { UnsoundRule(String), Unusable }`; `impl CodeBase { pub fn saturate(&mut self, limits: &SaturationLimits) -> Result<slotted_egraphs::Report, SaturateError> }`. `search_expr` and `search_statements` return `SearchError::Unusable` once a saturation has been abandoned.

Approach: move the e-graph into `Runner::new(CAnalysis).with_egraph(..)` with the limits, run it under `std::panic::catch_unwind(AssertUnwindSafe(..))`, move it back on success. On a panic (an unsound rule makes `CAnalysis::merge` assert on two different constants) the e-graph is lost: leave an empty one, mark the `CodeBase` unusable, return `UnsoundRule(<panic message>)`. The default panic hook still prints to stderr; that is accepted.

- [ ] **Step 1: Write the failing tests** (`code_base(src)` helper; rules added through `add_rules` with `RuleSpec::new(..)` (and `add_rules_json` where a file or JSON is meant)):
  - `mul_two_makes_an_add_match`: `int f(int x) { return x * 2; }`, rule `mul-two`: lhs `(mul ?a 2)`, rhs `(add ?a ?a)`; before `saturate`, `search_expr("(add ?a ?a)")` has 0 matches, after it has 1 and that match's span covers the text `x * 2`.
  - `an_explicit_pat_tag_fires_like_no_tag`: the same rule with `lhs_tag` and `rhs_tag` set to `"pat"` gives the same match count.
  - `a_rule_can_end_in_a_bare_number`: rule `mul-zero`: lhs `(mul ?a 0)`, rhs `0` on `return x * 0;`; after saturating, `search_expr("0")` finds the span of `x * 0`.
  - `gt_lt_flips_a_comparison`: rule `gt-lt`: `(gt ?a ?b)` to `(lt ?b ?a)` on `return a > b;`, then `(lt ?x ?y)` has 1 match.
  - `const_condition_gates_the_rule`: rule `swap`: `(mul ?a ?b)` to `(add ?b ?a)` when `const ?b`; `x * 2` gives a match for `(add ?p ?q)`, `x * y` gives none.
  - `nonzero_condition_gates_the_rule`: rule `cancel`: `(div (mul ?a ?b) ?b)` to `(add ?a 0)` when `nonzero ?b`; `(x * 2) / 2` matches `(add ?p 0)`, `(x * 0) / 0` does not.
  - `saturate_without_rules_stops_saturated` (stop reason `Saturated`) and `saturate_can_run_twice`.
  - `a_growing_rule_stops_at_the_node_limit`: rule `grow`: `(add ?a ?b)` to `(add ?a (add ?b 0))` (not `(add (add ?a ?b) ?b)`, which saturates because the new node lands in the matched class) with `node_limit: 200`; stop reason `NodeLimit`, and `search_expr("(add ?a ?b)")` still returns matches afterwards.
  - `an_iteration_limit_is_reported`: same rule, `iter_limit: 2`, large node limit, stop reason `IterationLimit`.
  - `a_rule_list_and_a_rule_file_give_the_same_graph`: same two rules as a `Vec<RuleSpec>` and as a JSON file; equal `Report.egraph_nodes`, `egraph_classes` and equal match counts.
  - `an_unsound_rule_is_an_error_not_a_panic`: rule `bad`: `(add ?a ?b)` to `?a` on `return 1 + 2;` returns `Err(SaturateError::UnsoundRule(_))`; a following `search_expr` is `Err(SearchError::Unusable)` and a second `saturate` is `Err(SaturateError::Unusable)`.
- [ ] **Step 2: Run** `cargo test -p csearch-core codebase::tests::saturate` — Expected: FAIL.
- [ ] **Step 3: Implement** `saturate`, `SaturationLimits`, `SaturateError` and the `Unusable` state as described.
- [ ] **Step 4: Run** `cargo test -p csearch-core` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): saturate a CodeBase under limits`.

### Task 6: CLI flags

**Files:**
- Modify: `crates/csearch-cli/src/lib.rs` (`run` takes the rules and limits), `crates/csearch-cli/src/main.rs` (flags)
- Create: `crates/csearch-cli/tests/rules.rs` (process-level)
- Test: unit tests in `lib.rs`; process tests in `tests/rules.rs`

**Interfaces:**
- Consumes: `CodeBase::add_rules_file` (JSON), `saturate`, `SaturationLimits`, `RuleError`, `SaturateError`.
- Produces: `pub struct Options { pub rule_files: Vec<std::path::PathBuf>, pub limits: SaturationLimits }` (with `Default`) and `pub fn run(src: &str, query: &Query, options: &Options) -> Result<Outcome, String>`. Flags: `--rules <FILE>` (repeatable), `--node-limit <N>`, `--iter-limit <N>`, `--time-limit <SECONDS>`. Saturation runs only when at least one rule file was given. A rule error becomes `Err("error text naming the rule")`; a limit stop adds `warning: saturation stopped at <reason> ...` to `Outcome.stderr` and still succeeds.

- [ ] **Step 1: Write the failing tests.** Unit (`lib.rs`): `a_rule_makes_the_other_form_match` (`x * 2` source, `mul-two` JSON rule file, pattern `(add ?a ?b)`, stdout is `1 match` plus that line); `without_rules_the_other_form_does_not_match`; `a_malformed_rule_is_an_error_naming_the_rule`; `a_limit_stop_warns_on_stderr_and_still_prints_matches`. Process (`tests/rules.rs`, `env!("CARGO_BIN_EXE_csearch-cli")`, files under `env!("CARGO_TARGET_TMPDIR")`): `a_malformed_rule_file_exits_non_zero_naming_the_rule` (stderr contains the rule name, status not success) and `matching_through_a_rule_file_exits_zero`.
- [ ] **Step 2: Run** `cargo test -p csearch-cli` — Expected: FAIL.
- [ ] **Step 3: Implement** `Options`, the new `run`, and the clap flags; update the existing `run` call sites and tests to pass `Options::default()`.
- [ ] **Step 4: Run** `cargo test --workspace` — Expected: PASS; then by hand `cargo run -p csearch-cli -- -e 'int f(int x) { return x * 2; }' --rules <file with mul-two> '(add ?a ?b)'` prints one match.
- [ ] **Step 5: Commit** `feat(cli): --rules and saturation limit flags`.

---

## Self-Review

- **Spec coverage:** format (struct and JSON; no S-expression text, 2026-12-12), tags, file/list input, saturate-once with limits and a stop-reason report (Tasks 2–5); validation of parse failure, unknown node, unbound variable, unknown condition and arity (Task 3); conditions `nonzero`/`const` (Task 3, gated in Task 5); fork work (Task 1); tests listed in the spec's section (Tasks 3–6); "Done when" (Task 6). Deliberately not here: the folding-off check on `nonzero`/`const` (item 2), `@multi`, `@seq`, and the spec's `try_new` and "condition hook" in the fork, dropped because `from_parts` with `ConditionalApplier` already covers them.
- **Behaviour pinned in the spec:** `add_rules` may be called repeatedly and `saturate` re-run (Tasks 4, 5); `search` before `saturate` works (Task 5, first test); rule-created nodes carry no span and the match reports the written code's span (Task 5, first test).
- **Types:** `RuleError`/`RuleErrorKind`/`Side`/`TaggedSide` (Task 2) are the ones matched in Tasks 3–4 and 6; `compile_rule` returns the `Rewrite<CSubset, CAnalysis>` that `CodeBase.rules` stores; `SaturationLimits` is what the CLI's `Options` carries.
- **Open choices flagged for Juan:** default limits (Task 5); the unsound-rule route (catch and mark unusable, chosen 2026-12-11).
