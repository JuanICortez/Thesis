# Source Rewrite Stage Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the Rust normalize passes with built-in ast-grep rules that run on the C text before translation, with every reported span still in the original source.

**Architecture:** A new `source_rewrite` module in `csearch-core` runs embedded YAML rules in fixed phases to a fixed point, expanding each `fix` template itself so verbatim copies are recorded as copy segments. The resulting `SpanMap` is applied once, at the lowering boundary (`LoweredUnit`, plus the one pattern error span). A golden snapshot of today's pipeline is the oracle; once the rules alone reproduce it, the four Rust passes, `hoist_declarations` and the `normalize` module are deleted.

**Tech Stack:** Rust, ast-grep 0.51.x (`ast-grep-core`, `ast-grep-config`, `ast-grep-language` with only `tree-sitter-c`), existing `treecparser`, pytest/maturin for the Python check.

**Spec:** `docs/superpowers/specs/2026-12-21-source-rewrite-stage-design.md`. The throwaway spike in `crates/csearch-rewrite-spike/` (untracked) holds working code and rules to port in Tasks 3 and 5; it is deleted in Task 3.

## Global Constraints

- ast-grep **0.51.x**; 0.43 cannot embed (`tree-sitter` 0.26 vs `treecparser`'s 0.27). Language feature `tree-sitter-c` only, `default-features = false`.
- Rules are embedded (`include_str!`) and compiled once (`OnceLock`). A bad built-in rule is a test failure, never a runtime error path.
- Nothing in the CLI or Python API changes. `csearch-py` must still build with maturin.
- Spans in the CAst stay in rewritten-text coordinates; only the lowering boundary remaps (`LoweredUnit`, `lower_wrapped`'s error span).
- `fix:` templates use `$$$X` for multi-captures (a plain `$X` expands to nothing); a `fix` starting with `{` must be double-quoted in YAML.
- Rule guards copied from the Rust passes: duplicated operands are plain identifiers; a statement replaced by several statements must have a block parent.
- Source with syntax errors is returned unrewritten with an identity map. At most 16 rounds per phase; stop silently, never panic.
- Project rules (Juan's CLAUDE.md): use `ast-grep` for code-structure searches, not grep; docstrings say only what the item does; comments at most 2 lines; temp files in `.tmp/` of the session folder, never `/tmp`.
- Commits: at the start, ask Juan whether commits are allowed on the new branch `source-rewrite-stage` (cut from the current branch). Never push or merge. Do not touch Juan's other uncommitted files under `docs/` and `examples/`.
- Test command: `cargo test --workspace --exclude slotted-egraphs --no-fail-fast` (the fork crate has 3 known failing tests in `crates/slotted-egraphs/tests/entry.rs`; ignore). Python: build with `cd crates/csearch-py && VIRTUAL_ENV=<repo>/.tmp/venv PATH=<repo>/.tmp/venv/bin:$PATH maturin develop`, then `.tmp/venv/bin/pytest crates/csearch-py/tests`.

## Review Focus

Inputs the spec implies but no happy-path test exercises; each has its test in the task named.

1. Source with a syntax error plus rewritable constructs: text unchanged, identity map, spans intact (Task 4).
2. Non-ASCII source containing a rewritten construct: Python character offsets and CLI lines stay original (Task 4).
3. Empty source and source with nothing to rewrite: identity, no panic, `reached_fixed_point` true (Task 3).
4. A function that is skipped as unsupported but contains rewritten code: its `skipped` error span is original (Task 4).
5. A pattern fragment containing a rewritable form (`a += 1`) matches code written `a = a + 1`, and a pattern error span is a fragment offset (Task 4).

---

### Task 1: Remove `hoist_declarations`

**Files:**
- Delete: `crates/csearch-core/src/normalize/hoist_declarations.rs`
- Modify: `crates/csearch-core/src/normalize/mod.rs` (module line, `PASSES` entry, ordering doc, the implemented-passes sentence), `crates/csearch-core/src/normalize/testing.rs` (the `hoist_declarations` comments in `CORPUS`; keep the inputs)
- Test: `crates/csearch-core/src/subset/tests/lower_stmts.rs`

**Interfaces:** Produces: a pipeline where an initialized local lowers to one `Assign` node and an uninitialized one to `Declare`, in source position.

- [ ] **Step 1: Write the failing test.** In `lower_stmts.rs` replace `a_declaration_with_a_value_is_an_assign_and_without_is_declare` with `a_declaration_stays_where_it_is_written`: for `int f(int x) { int y = 1; return y; }` assert `body(&with).children[0].node` is `CSubset::Assign(..)` and the body has 2 children; for `int f(int x) { g(); int y; y = 1; return y; }` assert children `[0]` is `Call`, `[1]` is `Declare`.
- [ ] **Step 2: Run it to see it fail.** `cargo test -p csearch-core a_declaration_stays_where_it_is_written` fails (a `Declare` comes first today).
- [ ] **Step 3: Delete the pass** (file, `mod`, `PASSES` entry, doc sentences). Run `cargo test -p csearch-core`; for each other failing test, change its expectation to the un-hoisted shape (an initialized local is one `Assign`, no leading `Declare`). Do not weaken assertions; a test that only passed because of hoisting is deleted with a one-line reason in the commit message.
- [ ] **Step 4: Verify.** Full workspace test command passes (except the 3 known fork failures); Python build and pytest pass.
- [ ] **Step 5: Commit** `remove hoist_declarations: declaration position does not affect the PartialOrder`.

---

### Task 2: Golden snapshot of the current pipeline

**Files:**
- Create: `crates/csearch-core/tests/golden.rs`, `crates/csearch-core/tests/golden/cases.txt`, `crates/csearch-core/tests/golden/expected.txt`

**Interfaces:** Produces: the oracle. `golden.rs` holds `fn cases() -> Vec<(String, String)>` (name, C source) and `fn render(cases: &[(String, String)]) -> String` (for each case a `=== name` header followed by `dump(&prepare(src))` using `csearch_core::pipeline::prepare` and `csearch_core::cast::dump`).

- [ ] **Step 1: Collect the cases.** `cases.txt` holds the sources, one per case, separated by lines `//// <name>`. Gather, with `ast-grep run -l rust -p '<helper>($S)' <file> --json` (find each file's helper name first): every source string in the `#[cfg(test)]` modules of `desugar_compound_assign.rs`, `desugar_incdec.rs`, `for_to_while.rs`, `do_while_to_while.rs`, plus every entry of `CORPUS` in `normalize/testing.rs`, plus the spike's cases in `crates/csearch-rewrite-spike/tests/*.rs`. Deduplicate. `cases()` also appends each file in `examples/c-samples/` (via `include_str!`) named after the file.
- [ ] **Step 2: Write the test** `golden_dumps_are_unchanged`: `render(&cases())` equals `include_str!("golden/expected.txt")`; when the env var `UPDATE_GOLDEN` is set, write the file instead. Also `every_case_has_a_section`: the number of `=== ` headers in `expected.txt` equals `cases().len()` and `cases().len() >= 60`.
- [ ] **Step 3: Generate once.** `UPDATE_GOLDEN=1 cargo test -p csearch-core --test golden`. Read the diff by eye for obvious garbage (empty dumps, panics). Then `cargo test -p csearch-core --test golden` passes without the variable.
- [ ] **Step 4: Commit** `add golden snapshot of the prepared CAst`.

---

### Task 3: The `source_rewrite` engine (span map, expansion, phases)

**Files:**
- Create: `crates/csearch-core/src/source_rewrite/{mod.rs,span_map.rs,expand.rs,rules.rs}`, `crates/csearch-core/src/source_rewrite/rules/{continue_gets_step,desugar_compound_assign,for_to_while,do_while_to_while,hoist_value_incdec}.yml` (copied from the spike's `rules/`), `crates/csearch-core/src/testing.rs` (`#[cfg(test)]`)
- Modify: `crates/csearch-core/Cargo.toml` (add `ast-grep-core = "0.51"`, `ast-grep-config = "0.51"`, `ast-grep-language = { version = "0.51", default-features = false, features = ["tree-sitter-c"] }`), `crates/csearch-core/src/lib.rs` (`pub mod source_rewrite;` and `#[cfg(test)] mod testing;`), root `Cargo.toml` (drop the spike member), `crates/csearch-core/src/normalize/testing.rs` (re-export `CORPUS` from `crate::testing`)
- Delete: `crates/csearch-rewrite-spike/` once its logic and tests are ported

**Interfaces:**
- Produces (`span_map.rs`): `pub struct CopySegment { pub new_start: usize, pub new_end: usize, pub old_start: usize }`; `pub struct EditRecord { pub old_start: usize, pub old_end: usize, pub new_start: usize, pub new_end: usize, pub copies: Vec<CopySegment> }`; `#[derive(Default, Clone, Debug)] pub struct SpanMap`; `SpanMap::identity() -> SpanMap`, `SpanMap::push_round(&mut self, edits: Vec<EditRecord>)`, `SpanMap::append(&mut self, later: SpanMap)`, `SpanMap::to_original(&self, span: Span) -> Span`.
- Produces (`mod.rs`): `pub struct Rewritten { pub text: String, pub map: SpanMap, pub reached_fixed_point: bool }`; `pub fn rewrite_source(src: &str) -> Rewritten`.
- Produces (`crate::testing`): `pub const CORPUS: &[&str]`, moved from `normalize/testing.rs`.

- [ ] **Step 1: Failing span-map tests** in `span_map.rs`, built from hand-written `EditRecord`s, named after the spike's behaviours: `identity_maps_every_span_to_itself`; `text_after_an_edit_shifts_back`; `a_span_inside_synthesized_text_snaps_to_the_whole_edit`; `a_span_starting_outside_and_ending_in_synthesized_text_covers_the_edit`; `a_span_inside_a_copy_maps_exactly`; `a_span_equal_to_a_copy_maps_to_the_original_range`; `nested_rounds_compose_newest_first`; `reordered_copies_fall_back_to_the_whole_edit` (a span whose mapped start would exceed its end returns the old range of the edit holding its start). Port the logic from the spike's `src/lib.rs` (`back`, `back_point`).
- [ ] **Step 2: Run, see them fail; implement `SpanMap`; run, see them pass.**
- [ ] **Step 3: Failing engine tests** in `source_rewrite/mod.rs`: `rewrite_source_with_nothing_to_rewrite_is_the_identity` (empty source and `int f(void) { return 1; }`: same text, `to_original` identity, `reached_fixed_point`); `source_with_a_syntax_error_is_returned_unrewritten` (`int f( { a += 1; for (` unchanged); `copied_text_maps_back_exactly` (port the spike's `text_copied_verbatim_by_a_rule_maps_back_exactly` and `synthesized_text_still_maps_to_the_whole_construct`); `rewrite_then_normalize_agrees_with_normalize_alone` over `CORPUS` and every case in `tests/golden/cases.txt` (`dump(normalize(translate(rewritten.text))) == dump(normalize(translate(src)))`); `rewrite_source_is_idempotent` and `rewrite_source_never_introduces_unsupported` (compare `unsupported_counts` of `translate(src)` and `translate(text)`) over the same inputs; `every_case_reaches_a_fixed_point`.
- [ ] **Step 4: Implement** `rewrite_source`, `expand` (`fn expand(template: &str, env: &MetaVarEnv<'_, StrDoc<SupportLang>>, text: &str) -> (String, Vec<CopySegment>)`, from the spike), and `rules.rs` (a phase table `const PHASES: &[&[&str]]` of embedded YAML, compiled once into `static COMPILED: OnceLock<Vec<Vec<CompiledRule>>>`). Starting phases: `[continue_gets_step]`, then `[desugar_compound_assign, for_to_while, do_while_to_while, hoist_value_incdec]`, as in the spike's `rewrite_all`. Read each rule's `id` and `fix` template from the parsed `RuleConfig` (`rule.id`; `serde_json::to_value(&rule.fix)` gives the template string, since `SerializableFixer` is not exported); if that does not work, parse the YAML with `serde_saphyr` instead. No line scanner. A source whose tree has any `ERROR` or missing node gets the identity result.
- [ ] **Step 5: Run, see everything pass.** Then delete the spike crate and its workspace member; `cargo test --workspace --exclude slotted-egraphs` passes.
- [ ] **Step 6: Commit** `add the source_rewrite engine and port the spike rules`.

---

### Task 4: Wire the stage in and remap at the lowering boundary

**Files:**
- Modify: `crates/csearch-core/src/pipeline.rs`, `crates/csearch-core/src/subset/lower/unit.rs`, `crates/csearch-core/src/span.rs`, `crates/csearch-core/src/pattern/wrap.rs`
- Test: `crates/csearch-core/src/pipeline.rs` (tests module), `crates/csearch-core/src/pattern/` tests, `crates/csearch-cli/tests/cli.rs`, `crates/csearch-py/tests/test_search.py`

**Interfaces:**
- Consumes: `rewrite_source`, `SpanMap` from Task 3.
- Produces: `pub fn prepare_mapped(src: &str) -> (TranslationUnit, SpanMap)` (rewrite, translate, normalize, fold); `pub fn prepare(src: &str) -> TranslationUnit` unchanged in signature, now `prepare_mapped(src).0`; `SpanTree::remap(&mut self, map: &SpanMap)`; `LoweredUnit::remap_spans(&mut self, map: &SpanMap)` (the `spans` tree and each `skipped[i].error.span`); `lower_source` returns a unit already remapped.

- [ ] **Step 1: Failing tests.**
  - `pipeline.rs`: `a_match_over_a_rewritten_for_loop_reports_the_original_condition` (load `lower_source` into a `CodeBase`, `search_expr("(lt ?a ?b)")`, the span slices back to `i < n` in the original); `a_skipped_function_reports_an_original_span` (a function with `goto` after a `for`: `skipped[0].error.span` slices to the `goto` text in the original); `source_with_a_syntax_error_keeps_original_spans`; `non_ascii_source_with_a_rewrite_maps_correctly` (a `/* é */` comment before `a += 1;`, search `(add ?a ?b)` hits slice back to `a += 1`).
  - `pattern` tests: `a_pattern_with_a_compound_assignment_matches_the_expanded_code` (`compile_stmts_pattern("a += 1")` finds `a = a + 1;` in a loaded function); `a_pattern_error_span_is_a_fragment_offset` (an unlowerable fragment that also contains `x += 1;` before the failure reports `at <start>..<end>` offsets into the fragment as written).
  - `cli.rs`: `a_match_in_a_rewritten_loop_prints_the_original_line` (`-e` with a three-line source whose line 3 is `    for (int i = 0; i < n; i++) {`, query `(lt ?a ?b)`; stdout contains `3 |     for (int i = 0; i < n; i++) {`).
  - `test_search.py`: `test_spans_in_a_rewritten_loop_are_original_character_offsets` (the same source with a non-ASCII comment; `texts(src, match.spans) == ["i < n"]`).
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement** the interfaces above. `lower_source` = `prepare_mapped`, `lower_translation_unit`, `remap_spans`. `lower_wrapped` uses `prepare_mapped` and passes the error span through `map.to_original` before `Wrapped::within`. `CodeBase`, `spans_of`, the CLI renderer and `CharOffsets` are not touched.
- [ ] **Step 4: Run.** Core, CLI and (after a maturin rebuild) Python tests pass; the golden test still passes (the Rust passes still run).
- [ ] **Step 5: Commit** `run source rewriting before translation and remap spans at lowering`.

---

### Task 5: Reach parity so the rules alone reproduce the golden set

**Files:**
- Create: `crates/csearch-core/src/source_rewrite/rules/{desugar_incdec,comma_statement,brace_for_body,for_defaults}.yml`; `crates/csearch-core/src/source_rewrite/rules/for_to_while.yml` is rewritten into the full variant family
- Modify: `crates/csearch-core/src/source_rewrite/rules.rs` (phase table), `continue_gets_step.yml`
- Test: `crates/csearch-core/tests/parity.rs` (new), `crates/csearch-core/src/source_rewrite/tests.rs` (per-rule cases)

**Interfaces:**
- Consumes: `rewrite_source`, `crates/csearch-core/tests/golden/{cases.txt,expected.txt}`.
- Produces: `const KNOWN_GAPS: &[&str]` in `parity.rs`, the case names the rules alone do not yet reproduce. It must be empty at the end of the task.

- [ ] **Step 1: Failing parity test** `rules_alone_reproduce_the_golden_set`: for each golden case, `dump(fold_constants(build_translation_unit(&rewrite_source(src).text)))` (no `normalize`) equals that case's section of `expected.txt`; cases named in `KNOWN_GAPS` must instead differ, so the list cannot go stale. Seed `KNOWN_GAPS` with every case that fails today.
- [ ] **Step 2: Statement-level rules.** Add `desugar_incdec` (four rules: `$X++;`, `$X--;`, `++$X;`, `--$X;` to `$X = $X + 1;` or `- 1;`, operand must be an identifier, any parent) and `comma_statement` (`$A, $B;` to `$A; $B;`, block parent only, so `a, b, c;` splits over rounds). Move `desugar_compound_assign`, `desugar_incdec` and `comma_statement` to a last phase so they cannot race the `for` and `continue` rules. Remove the cases they fix from `KNOWN_GAPS`; per-rule tests in `tests.rs`: `i++;`, `--i;` become assignments; `arr[i++]++;` is untouched; `a, b;` splits; `if (c) a, b;` is untouched.
- [ ] **Step 3: `for` completeness.** (a) `brace_for_body`: a `for` whose body is not a block gets `{ $S }` around the body node only. (b) `for_defaults`: a `for` with no condition gets `1` (the header is rewritten from its captured init and step; keep one variant per init/step presence). (c) `for_to_while`: one rule per init kind (declaration, expression, none) times step (present, absent), accepting comma init and comma step (emitted as expression statements for `comma_statement` to split); the no-step variants carry no `continue` guard. (d) `continue_gets_step`: drop the comma constraint and the initializer/condition requirements, keep "enclosing `for` has a step and a block body". Per-rule tests: `for (;;) { g(); }` becomes `while (1) { g(); }`; `for (; n; n--) { g(n); }`; `for (int i = 0; i < n;) { i++; }`; `for (i = 0, j = n; i < j; i++, j--) { }`; `for (...) g(i);`; a `continue` in each form gets the step; the nested-loop `continue` stays; an `else { continue; }`.
- [ ] **Step 4: Resolve each remaining gap** by fixing the rule, not the golden file. The one allowed difference is a `continue` inside an unmodelled `switch` inside a `for`: the rules insert the step where the Rust pass documented an accepted loss. Update that golden section in this commit and say why in the commit message.
- [ ] **Step 5: Done when** `KNOWN_GAPS` is empty, `parity` and `golden` pass, and `every_case_reaches_a_fixed_point` still passes.
- [ ] **Step 6: Commit** `bring the rewrite rules to parity with the Rust passes`.

---

### Task 6: Delete the Rust passes and `normalize`

**Files:**
- Delete: `crates/csearch-core/src/normalize/` (all passes, `testing.rs`, `mod.rs`, `flatten_blocks.rs`); `crates/csearch-core/tests/parity.rs` and its `KNOWN_GAPS`
- Create: `crates/csearch-core/src/cast/walk.rs`, `docs/adr/0003-syntactic-normalization-is-rule-based.md`
- Modify: `crates/csearch-core/src/{lib.rs,fold.rs,pipeline.rs,cast/mod.rs}`, `crates/csearch-core/src/subset/tests/{mod.rs,lower_tu.rs}`, `README.md`, `docs/CST_TO_CAST_PLAN.md`, `docs/CST_TO_CAST_STATUS.md`

**Interfaces:**
- Consumes: Task 5's zero-gap parity.
- Produces: `crate::cast::walk::for_each_statement_mut` (moved from `normalize/walk.rs`; `fold.rs` uses it; drop `flat_map_statements`, only `for_to_while` used it); the pipeline `prepare_mapped` = rewrite, translate, fold; test helper `fn rewritten_unit(src: &str) -> TranslationUnit` in `subset/tests/mod.rs` (translate of `rewrite_source(src).text`, no folding) replacing the `normalize(...)` calls in `function_of` and `normalized`.

- [ ] **Step 1: Confirm the gate.** `cargo test -p csearch-core --test parity --test golden` pass with `KNOWN_GAPS` empty.
- [ ] **Step 2: Move `walk`** to `cast/walk.rs`, point `fold.rs` at it; the workspace compiles and tests pass.
- [ ] **Step 3: Delete the passes and `normalize`**, drop `normalize` from `pipeline.rs`, `lib.rs` and `cast/mod.rs`, switch the two `subset/tests` helpers to `rewritten_unit`, delete `parity.rs`. The contract tests now live on `rewrite_source` (idempotence, no new `Unsupported`, fixed point from Task 3); nothing else enrolls passes.
- [ ] **Step 4: Verify.** Full workspace test command; `golden` unchanged; Python build and pytest; `ast-grep run -l rust -p 'normalize($$$A)' crates` finds no stage-2 use.
- [ ] **Step 5: Docs.** Write ADR 0003 (rules before translation, internal and fixed order, spans remapped at lowering, `hoist_declarations` and `flatten_blocks` dropped and why, Rust fallback deliberately absent). Update README's pipeline description and the two CST_TO_CAST docs where they describe stage 2. Update the memory notes `ast-grep-rewrite-spike` and `cst-to-cast-refactor-status`.
- [ ] **Step 6: Commit** `retire normalize: syntactic passes are now source rewrite rules`.

---

## Self-review

- **Spec coverage:** hoist removal (Task 1), snapshot first (2), engine + SpanMap + syntax-error identity + round limit (3), `prepare_mapped`, lowering-boundary remap, pattern path (4), parity rules and `continue`/`switch` difference (5), deleting passes, `normalize`, docs (6). Internal-only rules and unchanged CLI/Python API are global constraints.
- **Types:** `SpanMap`, `Rewritten`, `rewrite_source`, `prepare_mapped`, `remap_spans`, `KNOWN_GAPS`, `rewritten_unit` are named identically in every task that uses them.
- **Left to the executor, per the spec:** file layout inside `source_rewrite/`, how `rule.fix` is read, and the exact YAML of the new rules.
