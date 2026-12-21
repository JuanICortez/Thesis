# Search CLI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `csearch-cli` binary that loads C (file or `-e` string), searches it with an expression or statement pattern, and prints the matching source lines.

**Architecture:** `csearch-cli` becomes a lib (`src/lib.rs`: line rendering and a `run` function that drives the existing pipeline and returns the text to print) plus a thin `main.rs` (clap parsing, I/O, exit codes). No change to `csearch-core`.

**Tech Stack:** Rust 2021, `clap` 4 (`derive`), existing `csearch-core` (`build_translation_unit`, `normalize`, `lower_translation_unit`, `CodeBase`).

**Spec:** `docs/superpowers/specs/2026-12-09-search-cli-design.md`

## Global Constraints

- `clap` v4 with the `derive` feature is the only new dependency (Juan's choice).
- No changes to `csearch-core`; no rule saturation; no line:column, colour or JSON.
- Skipped/unsupported report goes to stderr; matches go to stdout.
- Exit code 0 on success, even with zero matches; non-zero on bad pattern, unreadable file, or bad arguments.
- Docstrings say only what a function does; comments at most 2 lines (user's global rules). Temp files go in a `.tmp/` folder, not `/tmp`.

## Review Focus

- Source with CRLF line endings: printed line text must not carry a trailing `\r`. (Task 1)
- Source whose last line has no trailing newline, and an empty source. (Task 1)
- A pattern with no matches prints `0 matches` and exits 0. (Task 2)
- A malformed pattern (`(add ?a`) prints an error and exits non-zero, never panics. (Task 2)
- Neither a file nor `-e`, or both, is a usage error; `--stmts` with no tokens is a usage error. (Task 2)
- C the pipeline cannot lower (a global variable) still searches the rest and lists the skipped item on stderr. (Task 2)

---

### Task 1: Line rendering

**Files:**
- Modify: `crates/csearch-cli/Cargo.toml` (add `clap = { version = "4", features = ["derive"] }`)
- Create: `crates/csearch-cli/src/lib.rs`
- Test: unit tests in `crates/csearch-cli/src/lib.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Consumes: `csearch_core::span::Span { start, end }` (byte offsets, `end` exclusive).
- Produces: `pub fn lines_of<'a>(src: &'a str, spans: &[Span]) -> Vec<(usize, &'a str)>` — the 1-based line number and text (no `\n`, no trailing `\r`) of every line any span touches, sorted by line number, each line once.
  `pub fn render_rows(rows: &[(usize, &str)], width: usize) -> String` — one `"{number:>width$} | {text}\n"` per row.

**Learning-style note:** Juan writes the body of `lines_of` (the span → line mapping); the implementer adds a `TODO(human)` there, the tests below, and hands it over.

- [ ] **Step 1: Write the failing tests** in `lib.rs`, named and asserting:
  - `a_span_inside_one_line_gives_that_line`: src `"a\nb + c\nd"`, span over `b + c` → `[(2, "b + c")]`.
  - `a_multi_line_span_gives_every_line_it_covers`: span from line 1 into line 3 → three rows.
  - `overlapping_spans_give_each_line_once`: two spans on the same line → one row.
  - `rows_come_out_in_line_order_whatever_the_span_order`.
  - `the_last_line_without_a_newline_is_found`: src `"a\nb"`, span on `b` → `[(2, "b")]`.
  - `crlf_is_not_part_of_the_text`: src `"a\r\nb\r\n"`, span on `a` → `[(1, "a")]`.
  - `no_spans_give_no_rows` and `an_empty_source_gives_no_rows` (empty source with an empty span `0..0` → `[(1, "")]` is acceptable; pick one and pin it).
  - `render_rows_pads_the_number_to_the_width`: `render_rows(&[(3, "x")], 3)` == `"  3 | x\n"`.
- [ ] **Step 2: Run** `cargo test -p csearch-cli` — Expected: FAIL (functions not defined / `todo!()`).
- [ ] **Step 3: Implement** `lines_of` (human) and `render_rows` (implementer).
- [ ] **Step 4: Run** `cargo test -p csearch-cli` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(cli): map spans to source lines` (only when Juan asks to commit).

### Task 2: Query pipeline, clap front end, end-to-end tests

**Files:**
- Modify: `crates/csearch-cli/src/lib.rs`, `crates/csearch-cli/src/main.rs`
- Test: `crates/csearch-cli/tests/cli.rs`

**Interfaces:**
- Consumes: Task 1's `lines_of`, `render_rows`; `csearch_core::{translate::build_translation_unit, normalize::normalize, subset::lower_translation_unit, codebase::{CodeBase, SearchError}}`.
- Produces:
  - `pub enum Query { Expr(String), Stmts(Vec<String>) }`
  - `pub struct Outcome { pub stdout: String, pub stderr: String }`
  - `pub fn run(src: &str, query: &Query) -> Result<Outcome, String>` — `Err` holds a message for a bad pattern (`SearchError` rendered with `{:?}`).
  - In `main.rs`: a clap `#[derive(Parser)] struct Cli { #[arg(short, long)] expr: Option<String>, #[arg(long)] stmts: bool, #[arg(required = true, num_args = 1..)] rest: Vec<String> }` and a pure `fn resolve(cli: Cli) -> Result<(String, Query), String>`: with `--expr`, `rest` are the patterns; otherwise `rest[0]` is a file path read to a string and the remainder are the patterns; without `--stmts` exactly one pattern is required, with it at least one.

- [ ] **Step 1: Write failing library tests** in `lib.rs` tests, using the sample `"int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"`:
  - `an_expression_match_prints_its_line`: `Query::Expr("(add ?a ?b)")` → `stdout` is `"1 match\n3 |     c = a + b;\n"` (width = digits of the file's line count).
  - `no_match_prints_zero_matches`: `Query::Expr("(sub ?a ?b)")` → `stdout == "0 matches\n"`.
  - `a_statement_pattern_prints_each_token_line`: `Query::Stmts(["...", "(assign ?l ?r)", "..."])` → stdout contains line 3's text.
  - `a_malformed_pattern_is_an_error_not_a_panic`: `Query::Expr("(add ?a")` → `Err(_)`.
  - `an_unlowerable_item_is_reported_on_stderr_and_the_rest_still_searches`: source `"int g;\nint f(int a, int b) { return a + b; }\n"` → `stderr` non-empty, `stdout` starts `"1 match"`.
- [ ] **Step 2: Run** `cargo test -p csearch-cli` — Expected: FAIL.
- [ ] **Step 3: Implement `run`** in `lib.rs`: pipeline `lower_translation_unit(&normalize(build_translation_unit(src)))` → `CodeBase::load` → `search_expr` / `search_statements` (build the `&[&str]` from the owned tokens). One match → its spans (statement match: `spans` flattened per token, in order) → `lines_of` → `render_rows`. Header is `"{n} match(es)\n"` (`1 match`, otherwise `N matches` — my call). `stderr` lists each `Skipped` (`name`, `error`) one per line.
- [ ] **Step 4: Implement `main.rs`**: parse `Cli`, `resolve`, call `run`, print `stdout` / `stderr`, print errors to stderr and `std::process::exit(1)` on `Err`. Replace the stub.
- [ ] **Step 5: Write failing process tests** in `tests/cli.rs` using `env!("CARGO_BIN_EXE_csearch-cli")` and `std::process::Command`, with temp files under the crate's own `.tmp/` folder (not `/tmp`):
  - `a_file_and_a_pattern_print_the_matching_line` (exit 0, stdout has the line).
  - `dash_e_takes_the_source_inline`.
  - `stmts_mode_takes_tokens_after_the_source`.
  - `zero_matches_still_exits_zero`.
  - `a_malformed_pattern_exits_non_zero_with_a_message`.
  - `no_source_at_all_is_a_usage_error`, `a_missing_file_exits_non_zero`, `stmts_with_no_tokens_is_a_usage_error`.
- [ ] **Step 6: Run** `cargo test -p csearch-cli` — Expected: all PASS. Then try by hand: `cargo run -p csearch-cli -- -e 'int f(int a,int b){return a+b;}' '(add ?a ?b)'` prints `1 match` and the line.
- [ ] **Step 7: Commit** `feat(cli): search a C program with an s-expression pattern` (only when Juan asks to commit).

## Self-Review

- **Spec coverage:** file/`-e` input (Task 2 `resolve`), `--stmts` (Task 2), line-number + text output and multi-line spans (Task 1), `0 matches` and exit codes (Task 2), stderr report (Task 2), clap and `lib.rs` split (both). No spec item without a task.
- **Types:** `Query`, `Outcome`, `lines_of`, `render_rows`, `run` are named identically in both tasks.
- **Open calls I made (mark for review):** `1 match` singular; line-number width = digits of the file's line count; `Stmts` match prints all token lines in token order with no separator between matches.
