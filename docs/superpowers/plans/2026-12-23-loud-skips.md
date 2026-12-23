# Loud Skips Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A spec run fails, naming function, construct and line, when its source has a skipped item.

**Architecture:** The native binding stops flattening the skip error to a debug string and returns `(name, kind, start)`; the Python `Skipped` becomes `(name, kind, line)`; `SearchSpec.run` raises `SkippedError` unless `allow_skipped`; the YAML `config` gains `allow-skipped`; the command line keeps skip-and-report on its flag path.

**Tech Stack:** Rust (pyo3 binding in `csearch-py/src/codebase.rs`), Python 3.12, pytest, maturin.

**Spec:** `docs/superpowers/specs/2026-12-23-loud-skips-design.md`

## Global Constraints

- Do not touch `README.md` (Juan's uncommitted edits); commit by explicit path only.
- Do not change `csearch-core` or the Rust `csearch-cli`.
- Preprocessor items (`kind` starting `preproc_`) never fail a run.
- Temporary files go in `.tmp/` of the repo root; the venv is `.tmp/venv` (rebuild with `maturin develop` from `crates/csearch-py` with `VIRTUAL_ENV=$PWD/../../.tmp/venv PATH=$PWD/../../.tmp/venv/bin:$PATH`).
- Comments at most 2 lines; docstrings say what a function does.

## Review Focus

- A source with a skipped function and a matching region elsewhere: strict fails, opt-out finds the match — Task 2.
- A source whose only skipped item is `#include`: never fails — Task 2.
- Several skips: all are listed in one message, in source order — Task 2.
- Non-ASCII text before the skipped statement: the line is still right (byte offset, not character offset) — Task 1.
- The flag-path command line still returns 0 and prints the skip — Task 3.

---

### Task 1: Typed skips

**Files:** Modify `crates/csearch-py/src/codebase.rs`, `crates/csearch-py/python/csearch/_native.pyi`, `crates/csearch-py/python/csearch/types.py`, `crates/csearch-py/python/csearch/searcher.py`. Test: `tests/test_codebase.py`, `tests/test_searcher.py`.

**Interfaces:**
- Produces: native `CodeBase.skipped -> list[tuple[str | None, str, int]]` = `(name, kind, start)`, `start` a byte offset into the original source; `Skipped(NamedTuple)` with fields `name: str | None`, `kind: str`, `line: int` (1-based); `Searcher.skipped -> list[Skipped]`.

- [ ] **Step 1: Write the failing tests.** `test_codebase.py`: change `test_an_unsupported_function_is_listed_in_skipped_with_its_name` to unpack `[(name, kind, start)]` and assert `name == "g"`, `kind == "goto"`... (use the kind the run reports; assert it is a non-empty string and `start` equals `GOTO.index("goto")` encoded length of the prefix). `test_searcher.py`: replace `test_a_skipped_item_has_a_name_and_an_error` with `test_a_skipped_item_has_a_name_a_construct_and_a_line`: source `"int ok() { return 1; }\nint g() { goto end; end: return 1; }"` → one skipped item with `name == "g"`, a non-empty `kind`, `line == 2`; and `test_a_skipped_line_counts_bytes_not_characters`: a source whose first line is a comment holding `é` followed by a function on line 2 that is skipped → `line == 2`.
- [ ] **Step 2: Run to verify they fail:** `cd crates/csearch-py && ../../.tmp/venv/bin/pytest -q tests/test_codebase.py tests/test_searcher.py` — Expected: FAIL (unpack / no `kind`).
- [ ] **Step 3: Implement.** `codebase.rs`: `skipped` returns `Vec<(Option<String>, String, usize)>` from `s.name`, `s.error.kind.clone()`, `s.error.span.start`; update the `.pyi`. `types.py`: `Skipped` fields `name`, `kind`, `line`. `searcher.py`: build each `Skipped` from the native tuple, computing `line` as `source.encode()[:start].count(b"\n") + 1`.
- [ ] **Step 4: Rebuild and run:** `maturin develop && pytest -q` — Expected: only tests that still use `.error` fail (fixed in Tasks 2 and 3); the new ones pass.
- [ ] **Step 5: Commit** `git add -- crates/csearch-py` (paths of the files above) `&& git commit -m "Type the skipped report: name, construct, line"`.

### Task 2: Strict spec runs

**Files:** Modify `crates/csearch-py/python/csearch/dsl/errors.py`, `dsl/spec.py`, `dsl/reader.py`, `python/csearch/__init__.py`. Test: `tests/test_spec_run.py`, `tests/test_spec_yaml.py`.

**Interfaces:**
- Consumes: `Searcher.skipped -> list[Skipped]` from Task 1.
- Produces: `class SkippedError(CSearchError)` in `dsl/errors.py`, exported from `csearch`; `SearchSpec.allow_skipped: bool = False` (a field after `limits`); YAML `config.allow-skipped: bool`.

- [ ] **Step 1: Write the failing tests** in `test_spec_run.py` with `SRC = "int ok() { return 1; }\nint g() { goto end; end: return 2; }\n"` and a statement pattern `"... return ?x; ..."`:
  - `test_a_spec_fails_when_a_function_was_skipped`: `pytest.raises(csearch.SkippedError, match=r"function g skipped: unsupported \w+ at line 2")`.
  - `test_the_message_names_the_opt_out`: the message contains `allow-skipped`.
  - `test_every_blocking_skip_is_listed`: two skipped functions → both names in the message, `g` before `h`.
  - `test_an_allowed_run_searches_the_rest`: `allow_skipped=True` → one match (the `ok` function's return), and `outcome.searcher.skipped` has the item.
  - `test_a_preprocessor_line_alone_never_fails`: source `"#include <x.h>\nint f() { return 1; }\n"` → runs, 1 match.
  In `test_spec_yaml.py`: `test_config_allow_skipped_is_read` (true → `spec.allow_skipped is True`, absent → `False`) and `test_allow_skipped_must_be_a_boolean` (`"yes"` quoted → `SpecError`).
- [ ] **Step 2: Run to verify they fail:** `pytest -q tests/test_spec_run.py tests/test_spec_yaml.py` — Expected: FAIL (`SkippedError` missing).
- [ ] **Step 3: Implement.** `SkippedError(CSearchError)` in `dsl/errors.py`. `SearchSpec.run`: after `load`, collect skips whose `kind` does not start with `preproc_`; if any and not `allow_skipped`, raise `SkippedError` with one line per skip (`function {name} skipped: unsupported {kind} at line {line}`, or `item skipped: ...` when `name` is `None`) and a final line naming `config.allow-skipped: true`. `ConfigModel` gains `allow_skipped: StrictBool = Field(default=False, alias="allow-skipped")`, passed through `SpecFile.to_spec`. Export `SkippedError` in `__init__.py`.
- [ ] **Step 4: Run to verify they pass:** `pytest -q tests/test_spec_run.py tests/test_spec_yaml.py` — Expected: PASS.
- [ ] **Step 5: Commit** the files above: `"Fail a spec run when the source has a skipped item"`.

### Task 3: Command line, docs and the corpus

**Files:** Modify `crates/csearch-py/python/csearch/cli.py`; update `tests/test_py_cli.py`, `tests/test_searcher.py` leftovers, any other test still using `.error`. Create `docs` note: add a line to the plan's spec only if wording changes.

**Interfaces:** Consumes `SearchSpec.allow_skipped`, `Skipped(name, kind, line)`.

- [ ] **Step 1: Write the failing tests** in `test_py_cli.py`: update `test_a_skipped_function_is_reported_on_stderr` to expect `err.startswith("skipped g: ")` and `"goto"` and `"line 1"` in it, with `code == 0` (flag path stays skip-and-report); add `test_a_spec_with_a_skipped_function_exits_one`: a `--spec` YAML (tmp_path) with an embedded source holding a skipped function → `code == 1`, `err.startswith("error: ")` and `"skipped"` in it; add `test_allow_skipped_in_a_spec_keeps_exit_zero_and_prints_the_skip`.
- [ ] **Step 2: Run to verify they fail:** `pytest -q tests/test_py_cli.py` — Expected: FAIL.
- [ ] **Step 3: Implement.** In `Command._spec` the flag path builds `SearchSpec(..., allow_skipped=True)`; the stderr line becomes `skipped {name}: {kind} at line {line}`. Fix every remaining use of the removed `Skipped.error` (`grep` the tests and `python/`).
- [ ] **Step 4: Full suites:** `cargo test -p csearch-core` (unchanged, must stay green) and `pytest -q` — Expected: PASS.
- [ ] **Step 5: Corpus check (not committed output).** Run all `corpus/**/*.yml` with `python -m csearch --spec`; Expected: no spec prints a bare `0 matches` while its source has a skipped function; report the new table (matches / 0 matches / skipped / pattern error) to Juan.
- [ ] **Step 6: Commit** `"Keep skip-and-report on the flag path; name the construct and line"`.
