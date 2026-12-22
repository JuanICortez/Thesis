# Search Spec (YAML) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One `SearchSpec` object, built from a YAML file or from the command-line flags, is the only input to the processing code.

**Architecture:** `csearch/dsl/spec.py` holds plain objects (`Limits`, `Source`, `SearchSpec`, `Outcome`) and `run()`; `csearch/dsl/reader.py` is the only PyYAML importer and turns a file into a `SearchSpec`; `Command` in `cli.py` keeps argument parsing and printing only.

**Tech Stack:** Python >= 3.12, PyYAML (new), pytest.

**Spec:** `docs/superpowers/specs/2026-12-22-search-spec-yaml-design.md`

## Global Constraints

- Python 3.12 and later; PyYAML imported only in `csearch/dsl/reader.py`, and imported lazily (inside `SearchSpec.from_yaml`) so `import csearch` works without reading YAML.
- `csearch/dsl/__init__.py` must NOT import `spec` or `reader` (`rules.py` imports `dsl`; that would be circular).
- Printed output, warnings and exit codes of the existing CLI do not change; the Rust-parity tests keep passing.
- User errors never produce a traceback; spec errors are `SpecError(CSearchError)` with messages `<path to the part>: <problem>` (`source`, `pattern`, `rules[0].lhs`, `config.node-limit`).
- Rule sides are C with `?name`; `when` is passed to Rust unchanged.
- Code style (Juan's CLAUDE.md): a docstring says only what the function does; comments at most 2 lines, only where hard to follow.
- Work on branch `python-front-end`; temporary files in `.tmp/`; run tests with `cd crates/csearch-py && source ../../.tmp/venv/bin/activate && python -m pytest tests -q`. Baseline: 133 passing.

## Review Focus

- `source` or `pattern` with both keys, or neither: `SpecError` naming the section.
- A relative `filepath` resolves against the YAML file's folder, whatever the current folder is.
- A mistyped key (`node_limit` for `node-limit`, `rule` for `rules`): `SpecError` naming the key, not silently ignored.
- A YAML file that is empty, a list, a scalar, or not valid YAML: `SpecError`, never a traceback.
- A limit that is negative, not a number, or a boolean (`true`): `SpecError`; `--spec` mixed with any other flag: usage error.

## File Structure

```
crates/csearch-py/pyproject.toml            modify: dependency
python/csearch/dsl/errors.py                create: SpecError
python/csearch/dsl/spec.py                  create: Limits, Source, SearchSpec, Outcome
python/csearch/dsl/reader.py                create: read_spec(path) (PyYAML)
python/csearch/searcher.py                  modify: accept Pattern objects
python/csearch/cli.py                       modify: Command builds a SearchSpec; --spec
python/csearch/__init__.py                  modify: exports
tests/data/job.yml                          create: a valid example used by tests
```

---

### Task 1: SpecError, Limits and Source

**Files:**
- Create: `crates/csearch-py/python/csearch/dsl/errors.py`, `crates/csearch-py/python/csearch/dsl/spec.py`
- Modify: `crates/csearch-py/pyproject.toml` (add `dependencies = ["pyyaml>=6"]` under `[project]`); install with `pip install pyyaml` in the venv
- Test: `crates/csearch-py/tests/test_spec_parts.py`

**Interfaces:**
- Produces: `class SpecError(CSearchError)` in `dsl/errors.py`; frozen dataclass `Limits(node_limit: int = 100_000, iter_limit: int = 30, time_limit: float = 60.0)` that raises `SpecError("config.<key>: must be a non-negative number")` for a negative, non-number or bool value (key written hyphenated, e.g. `config.node-limit`); `Source.file(path: str | PathLike) -> Source`, `Source.embedded(text: str) -> Source`, `Source.load() -> Searcher` (file read through `Searcher.from_file`, embedded through `Searcher.from_source`).

- [ ] **Step 1: Write the failing tests:** `Limits()` equals the three defaults; `Limits(node_limit=-1)`, `Limits(iter_limit=True)`, `Limits(time_limit="x")` each raise `SpecError` whose text contains `config.node-limit` / `config.iter-limit` / `config.time-limit`; `Source.embedded("int f(int a){return a+2;}").load().search("?x + 2")` has one match; `Source.file(tmp_path / "f.c").load()` works for a written file; `SpecError` is a `csearch.CSearchError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_spec_parts.py -q`; expect FAIL (module missing).
- [ ] **Step 3: Implement** the three classes and add the dependency line.
- [ ] **Step 4: Run** the new tests and the full suite; expect all PASS.
- [ ] **Step 5: Commit** ("Add SpecError, Limits and Source").

### Task 2: Searcher takes Pattern objects

**Files:**
- Modify: `crates/csearch-py/python/csearch/searcher.py`
- Test: `crates/csearch-py/tests/test_searcher.py`

**Interfaces:**
- Consumes: `ExprPattern`, `StatementPattern` (`patterns.py`, `.compile()`).
- Produces: `Searcher.search(pattern: str | ExprPattern)` and `Searcher.search_stmts(pattern: str | StatementPattern)`; a string behaves as before, an object is compiled with `.compile()`. Passing the wrong kind (a `StatementPattern` to `search`) raises `PatternError("expected an expression pattern")` (and the mirror message for `search_stmts`).

- [ ] **Step 1: Write the failing tests:** `search(ExprPattern("?a + ?b"))` equals `search("?a + ?b")` on `SAMPLE`; same for `search_stmts(StatementPattern("?l = ?r; ..."))`; the wrong kind raises `PatternError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_searcher.py -q`; expect FAIL.
- [ ] **Step 3: Implement** in `searcher.py`: a private helper that turns `str | Pattern` into a pattern object of the required class.
- [ ] **Step 4: Run** the full suite; expect all PASS.
- [ ] **Step 5: Commit** ("Searcher accepts pattern objects").

### Task 3: SearchSpec and run()

**Files:**
- Modify: `crates/csearch-py/python/csearch/dsl/spec.py`
- Test: `crates/csearch-py/tests/test_spec_run.py`

**Interfaces:**
- Consumes: `Source`, `Limits` (Task 1); `Searcher` with pattern objects (Task 2); `Rule`; `SaturationReport`; `Span`.
- Produces: frozen dataclass `SearchSpec(source: Source, pattern: ExprPattern | StatementPattern, rules: tuple[Rule | str, ...] = (), limits: Limits = Limits())` (a `str` rule is a rule-file path, as `Searcher.add_rules` takes); `SearchSpec.run() -> Outcome`; frozen dataclass `Outcome(searcher: Searcher, groups: list[list[Span]], report: SaturationReport | None)`. `run()` loads the source, adds every rule, saturates with the limits only if any rule was given (`report` is `None` otherwise), then searches with `search` or `search_stmts` according to the pattern class and returns the span group of each match. `SearchSpec.from_yaml(path)` is added in Task 4.

- [ ] **Step 1: Write the failing tests** on `"int f(int x) {\n    return x * 2;\n}\n"`: an expression spec finds `a + b` after a `Rule("mul-two", "?a * 2", "?a + ?a")` and `outcome.report.stop_reason == "saturated"`; without rules `outcome.report is None` and `groups == []`; a `StatementPattern` spec returns groups from `search_stmts`; `Limits(iter_limit=0)` gives `report.stop_reason == "iteration_limit"`; a rule path (`.json`) works like a `Rule`.
- [ ] **Step 2: Run** `python -m pytest tests/test_spec_run.py -q`; expect FAIL.
- [ ] **Step 3: Implement** `SearchSpec.run` and `Outcome`.
- [ ] **Step 4: Run** the full suite; expect all PASS.
- [ ] **Step 5: Commit** ("Add SearchSpec and run").

### Task 4: Reading a YAML file

**Files:**
- Create: `crates/csearch-py/python/csearch/dsl/reader.py`, `crates/csearch-py/tests/data/job.yml`
- Modify: `crates/csearch-py/python/csearch/dsl/spec.py` (add `SearchSpec.from_yaml`)
- Test: `crates/csearch-py/tests/test_spec_yaml.py`

**Interfaces:**
- Consumes: `SearchSpec`, `Limits`, `Source`, `SpecError` (Tasks 1, 3); `ExprPattern`, `StatementPattern`; `Rule`.
- Produces: `read_spec(path: str | PathLike) -> SearchSpec` in `reader.py`; `SearchSpec.from_yaml(path)` calls it (import inside the method). File shape and allowed keys are exactly those of the design's "The file" section: top level `config`, `source`, `pattern`, `rules`; `config` keys `node-limit`, `iter-limit`, `time-limit`; `source` one of `filepath` (resolved against the YAML file's folder) / `embedded`; `pattern` one of `expression` / `statement`; each rule `name`, `lhs`, `rhs` (strings, required), `when` (mapping), `lhs_tag`, `rhs_tag` (strings). `source` and `pattern` are required.

- [ ] **Step 1: Write the failing tests:** `tests/data/job.yml` (embedded source `int f(int x) { return x * 2; }`, expression `?a + ?b`, the `mul-two` rule) reads and `run()` finds one match; a `filepath` source is resolved from the YAML's folder even when the current folder is elsewhere (`monkeypatch.chdir`); one parametrized test of the Review Focus errors, each asserting the message contains the path: both/neither of `filepath`/`embedded` (`source`), both/neither of `expression`/`statement` (`pattern`), unknown top-level key, unknown `config` key `node_limit` (`config.node_limit`), `rules[0].lhs` missing, `rules[1]` not a mapping, `when` not a mapping (`rules[0].when`), empty file, a YAML list, invalid YAML syntax, a negative limit (`config.node-limit`); a missing YAML file is a `SpecError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_spec_yaml.py -q`; expect FAIL.
- [ ] **Step 3: Implement** `read_spec` with `yaml.safe_load`; validate with small helper functions, one per section; every failure raises `SpecError` with the path-first message; wrap `yaml.YAMLError` and `OSError`.
- [ ] **Step 4: Run** the full suite; expect all PASS.
- [ ] **Step 5: Commit** ("Read a search spec from YAML").

### Task 5: Command line on SearchSpec

**Files:**
- Modify: `crates/csearch-py/python/csearch/cli.py`
- Test: `crates/csearch-py/tests/test_py_cli.py`

**Interfaces:**
- Consumes: `SearchSpec.from_yaml`, `SearchSpec.run`, `Outcome`, `Source`, `Limits`, `SpecError`.
- Produces: `Command.parse()` builds a `SearchSpec` either from `--spec FILE` or from the existing flags (the flags build `Source`, the pattern class (`StatementPattern` with `--stmts`, else `ExprPattern`), `--rules` paths, and `Limits`); `Command.run()` only calls `spec.run()`, prints `skipped ...` lines and the saturation warning (from `outcome.report`) to stderr, and prints `MatchPrinter(outcome.searcher.source).render(outcome.groups)`. `--spec` together with `-e`, `--stmts`, `--rules`, a limit flag, or positional `FILE`/`PATTERN` is `parser.error` (exit 2). A `SpecError` prints `error: <message>` and exits 1. Output for the existing flag forms is byte-identical.

- [ ] **Step 1: Write the failing tests:** `--spec tests/data/job.yml` prints the same text as the equivalent flags (`-e SRC --rules rules.json "?a + ?b"`); `--spec` with `--stmts`, with `-e`, with a positional pattern, each exits with code 2; a spec file with an unknown key returns 1 with `error:` and the key's path on stderr; a limit-stopped YAML run prints the same warning line as the flags do.
- [ ] **Step 2: Run** `python -m pytest tests/test_py_cli.py -q`; expect FAIL on the new tests only.
- [ ] **Step 3: Implement** the changes in `Command`: `parse` builds the spec, `run` drives it; keep `_non_negative` and the existing argument definitions; make `args` optional (`nargs="*"`) with the count check done in `parse`.
- [ ] **Step 4: Run** the full suite including the Rust-parity tests; expect all PASS.
- [ ] **Step 5: Commit** ("Run the command line from a SearchSpec").

### Task 6: Public API and docs

**Files:**
- Modify: `crates/csearch-py/python/csearch/__init__.py`, `README.md` (working tree already has Juan's uncommitted edits: edit, do not stage or commit it; ledger a ruling)
- Test: `crates/csearch-py/tests/test_public_api.py`

**Interfaces:**
- Produces: `csearch.SearchSpec`, `csearch.Outcome`, `csearch.Source`, `csearch.Limits`, `csearch.SpecError`, `csearch.ExprPattern`, `csearch.StatementPattern`, imported from `.dsl.spec`, `.dsl.errors` and `.patterns` after the native star import.

- [ ] **Step 1: Write the failing test:** each name above is importable from `csearch`, and `python -m csearch --spec tests/data/job.yml` run by `subprocess` from the `csearch-py` folder exits 0 and prints `1 match`.
- [ ] **Step 2: Run** `python -m pytest tests/test_public_api.py -q`; expect FAIL.
- [ ] **Step 3: Update `__init__.py`**, and add a short "Search spec (YAML)" section to `README.md` with the example file and `csearch --spec job.yml`.
- [ ] **Step 4: Run** the full suite; expect all PASS.
- [ ] **Step 5: Commit** the code and test only ("Expose the search spec").

---

## Self-review notes

- Spec coverage: four sections (T4), `SearchSpec`/`Source`/`Limits`/`Outcome` (T1, T3), patterns as objects (T2), `--spec` and flags on one path (T5), `SpecError` path messages (T1, T4), PyYAML only in `reader.py` (T1, T4), non-goals untouched.
- Juan's `example.yml` sketch in `crates/csearch-py/` is left as he wrote it; the tested example is `tests/data/job.yml`.
