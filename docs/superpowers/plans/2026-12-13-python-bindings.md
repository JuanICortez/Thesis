# Python Bindings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Expose `csearch-core` to Python as `csearch.CodeBase.from_source`, rules, saturation, pattern compilation and both searches, returning character-offset spans.

**Architecture:** A maturin mixed-layout package: the native module `csearch._native` (PyO3, in `crates/csearch-py/src/`) is re-exported by a pure-Python `csearch/__init__.py`, which is where item 5's front end will live. Rust wrappers are one-to-one with core entry points; no surface syntax in Rust.

**Tech Stack:** Rust, PyO3 (`Bound` API, current registry version 0.29 or 0.30, `abi3-py38`), maturin, pytest.

**Spec:** `docs/superpowers/specs/2026-12-13-python-bindings-design.md`

## Global Constraints

- Spans returned to Python are **character offsets** into the `src` given to `from_source`; Rust byte offsets never leak.
- Errors: `csearch.CSearchError` base; subclasses `PatternError`, `RuleError`, `SearchError`, `SaturateError`, each carrying the Rust `Display`/`Debug` text.
- `saturate` defaults come from `SaturationLimits::default()` (node 100_000, iter 30, time 60 s); a limit stop is reported, not raised.
- No wildcard, `?a`, or `...` parsing in Rust or in the bindings.
- Temporary files and the virtualenv go under `.tmp/` in the repo root (user's rule), never `/tmp`.
- `cargo test --workspace` must keep passing: `pyo3/extension-module` is enabled by maturin (`pyproject.toml`), not in `Cargo.toml`.
- Rust comments ≤ 2 lines; doc comments say only what a function does.

## Review Focus

- Non-ASCII source (`"/* é */ int f() { return 1 + 2; }"`): spans slice back to the matched text with `src[s:e]`.
- Source where every function is skipped or the source is empty: `from_source` succeeds, `lowered == 0`, searches return `[]`.
- Search or `saturate` after an unsound rule: `SearchError`/`SaturateError`, not a crash or a hang.
- Rule dict with an unknown key, or a name added twice across two `add_rules` calls: `RuleError`, and no rule from the failed call is kept.
- `time_limit=0` and an iteration limit of 1: returns a report with the matching stop reason, graph still searchable.
- Malformed or empty pattern text, and an unbalanced S-expression, reach Python as `SearchError`, never a Rust panic.

---

### Task 1: Package scaffold and import smoke test

**Files:**
- Modify: `crates/csearch-py/Cargo.toml`, `crates/csearch-py/pyproject.toml`, `crates/csearch-py/src/lib.rs`
- Create: `crates/csearch-py/python/csearch/__init__.py`, `crates/csearch-py/tests/test_smoke.py`, `.gitignore` entries (`.tmp/`, `*.so`, `__pycache__/`)

**Interfaces:**
- Produces: native module `csearch._native` with `__version__: str`; Python package `csearch` re-exporting from `_native` (later tasks add names to both).

- [ ] **Step 1: Create the environment.** `python3 -m venv .tmp/venv && .tmp/venv/bin/pip install maturin pytest`.
- [ ] **Step 2: Write the failing test** `test_smoke.py::test_package_imports`: `import csearch; assert csearch.__version__ == "0.1.0"`.
- [ ] **Step 3: Configure the build.** In `Cargo.toml` pin pyo3 to the newest of 0.29/0.30 present in `~/.cargo/registry` with features `["abi3-py38"]` (no `extension-module`). In `pyproject.toml` add `[tool.maturin]` with `python-source = "python"`, `module-name = "csearch._native"`, `features = ["pyo3/extension-module"]`.
- [ ] **Step 4: Implement** `#[pymodule] fn _native(m: &Bound<'_, PyModule>) -> PyResult<()>` adding `__version__`, and `csearch/__init__.py` doing `from ._native import *` plus `__version__`.
- [ ] **Step 5: Build and run.** `cd crates/csearch-py && ../../.tmp/venv/bin/maturin develop && ../../.tmp/venv/bin/pytest tests -v` → PASS. Then `cargo test --workspace` from the repo root → still PASS.
- [ ] **Step 6: Commit** `add maturin scaffold for csearch-py`.

### Task 2: Errors, offsets, and `CodeBase.from_source`

**Files:**
- Create: `crates/csearch-py/src/errors.rs`, `crates/csearch-py/src/offsets.rs`, `crates/csearch-py/src/codebase.rs`, `crates/csearch-py/tests/test_codebase.py`
- Modify: `crates/csearch-py/src/lib.rs`, `crates/csearch-py/python/csearch/__init__.py`

**Interfaces:**
- Produces (Rust): `errors.rs` — `create_exception!` for `CSearchError(PyException)` and the four subclasses, plus `impl From<PatternError|RuleError|SearchError|SaturateError> for PyErr` (message = the error's text; `SearchError` has no `Display`, use its `Debug`).
- Produces (Rust): `offsets.rs` — `struct CharOffsets` with `fn new(src: &str) -> CharOffsets` and `fn span(&self, s: csearch_core::span::Span) -> (usize, usize)` converting byte → char offsets.
- Produces (Python): `csearch.CodeBase.from_source(src: str, materialize_constants: bool = False) -> CodeBase`; read-only properties `lowered: int`, `seen: int`, `skipped: list[tuple[str | None, str]]` (function name, error text), `rule_count: int`. `CodeBase` is `#[pyclass(unsendable)]` unless the core type is `Send`; builder checks.

- [ ] **Step 1: Write failing tests** in `test_codebase.py`: `from_source("int f(int a, int b) { return a + b; }")` has `lowered == 1`, `seen == 1`, `skipped == []`, `rule_count == 0`; a source with one unsupported function reports it in `skipped` with its name; `from_source("")` gives `lowered == 0`; `csearch.CSearchError` is a base of the four subclasses (`issubclass`).
- [ ] **Step 2: Run, expect FAIL** (`AttributeError: ... CodeBase`).
- [ ] **Step 3: Implement** `errors.rs`, `offsets.rs` (binary search over char-boundary byte offsets collected once), and `CodeBase::from_source` doing exactly the CLI chain: `build_translation_unit` → `normalize` → `lower_translation_unit` → `CodeBase::load_with(unit, CAnalysis { materialize_constants })`. The `CodeBase` wrapper stores the core value and a `CharOffsets`.
- [ ] **Step 4: Run** `maturin develop && pytest tests -v` → PASS.
- [ ] **Step 5: Commit** `add CodeBase.from_source and exception hierarchy`.

### Task 3: Pattern compilation and both searches

**Files:**
- Create: `crates/csearch-py/src/pattern.rs`, `crates/csearch-py/src/search.rs`, `crates/csearch-py/tests/test_search.py`
- Modify: `crates/csearch-py/src/lib.rs`, `crates/csearch-py/python/csearch/__init__.py`

**Interfaces:**
- Consumes: `CharOffsets::span`, error conversions (Task 2).
- Produces: `csearch.compile_expr_pattern(fragment: str) -> CompiledPattern` and `compile_stmts_pattern(fragment: str)`, where `CompiledPattern` has read-only `items: list[str]` and `binders: list[tuple[str, str]]`; `CodeBase.search_expr(pattern: str) -> list[Match]` with `Match.spans: list[tuple[int, int]]`; `CodeBase.search_statements(items: list[str]) -> list[StatementMatch]` with `StatementMatch.spans: list[list[tuple[int, int]]]`. `Match`/`StatementMatch` are frozen pyclasses; substitutions are not exposed.

- [ ] **Step 1: Write failing tests** (sample `"int f(int a, int b) {\n    int c;\n    c = a + b;\n    return c;\n}\n"`): `search_expr("(add ?a ?b)")` returns one match whose span slices to `"a + b"`; `compile_expr_pattern("a + b").items == ["(add (var $0) (var $1))"]`-shaped (assert `len(items) == 1` and `len(binders) == 2`, not the exact print); `search_statements(["...", "(assign ?l ?r)", "..."])` returns ≥1 match; `compile_stmts_pattern("x = 1; y = 2;")` has 2 items; `compile_stmts_pattern("if (a) { b = 1; }")` raises `PatternError`; `search_expr("(add ?a")`, `""` and `"(add ?a ?b)[...]"` raise `SearchError`. Non-ASCII: source `"int f() { /* é */ return 1 + 2; }"` — `src[s:e]` of the `(add ?a ?b)` match equals `"1 + 2"`. Source `""`: `search_expr("(add ?a ?b)") == []`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement** the wrappers by calling `compile_expr_pattern`, `compile_stmts_pattern`, `CodeBase::search_expr`, `search_statements`; map each `Span` with `CharOffsets::span`. For `search_statements` flatten nothing: keep one inner list per pattern element, as `StatementMatch.spans`.
- [ ] **Step 4: Run** `maturin develop && pytest tests -v` → PASS.
- [ ] **Step 5: Commit** `add pattern compilation and search bindings`.

### Task 4: Rules and saturation

**Files:**
- Create: `crates/csearch-py/src/rules.rs`, `crates/csearch-py/tests/test_rules.py`
- Modify: `crates/csearch-py/src/codebase.rs`, `crates/csearch-py/src/lib.rs`, `crates/csearch-py/python/csearch/__init__.py`

**Interfaces:**
- Consumes: `CodeBase` wrapper, error conversions.
- Produces: `CodeBase.add_rules(rules: list[dict]) -> None`, `add_rules_json(text: str)`, `add_rules_file(path: str | os.PathLike)`; `CodeBase.saturate(node_limit: int = 100_000, iter_limit: int = 30, time_limit: float = 60.0) -> SaturationReport` with read-only `stop_reason: str` (`"saturated" | "iteration_limit" | "time_limit" | "node_limit"`, or the `Other` text), `iterations: int`, `nodes: int`, `classes: int`, `seconds: float`.

- [ ] **Step 1: Write failing tests** with `x * 2` source `"int f(int x) {\n    return x * 2;\n}\n"` and rule `{"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}`: before saturating `search_expr("(add ?a ?b)") == []`; after `add_rules([rule])` + `saturate()` it has one match whose span slices to `"x * 2"` and `report.stop_reason == "saturated"`, `rule_count == 1`; `add_rules_json` and `add_rules_file` (tmp_path) give the same result; a dict with an unknown key, an unbound rhs variable (`"rhs": "(add ?a ?z)"`) and a name repeated across two calls each raise `RuleError` and leave `rule_count` unchanged; `saturate(iter_limit=1)` and `saturate(time_limit=0.0)` return a report with a non-`"saturated"` or valid stop reason and the graph stays searchable; unsound rule `{"name": "bad", "lhs": "(add ?a ?b)", "rhs": "?a"}` on `"int f() { return 1 + 2; }"` makes `saturate()` raise `SaturateError`, then `search_expr` raises `SearchError` and a second `saturate()` raises `SaturateError`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** `add_rules_json` and `add_rules_file` call the core methods directly. `add_rules(list[dict])` serializes with Python's `json.dumps` (via `py.import`) and calls `add_rules_json`, so there is one validation path. `saturate` builds `SaturationLimits` (`Duration::from_secs_f64`, reject negative with `ValueError`) and maps the core `Report`.
- [ ] **Step 4: Run** `maturin develop && pytest tests -v` → PASS.
- [ ] **Step 5: Commit** `add rules and saturation bindings`.

### Task 5: CLI parity test and status notes

**Files:**
- Create: `crates/csearch-py/tests/test_cli_parity.py`
- Modify: `docs/superpowers/specs/2026-12-10-roadmap-design.md` (point §4 to the new spec), memory file `roadmap-2026-12-10.md`

**Interfaces:**
- Consumes: everything above; the built CLI binary at `target/debug/csearch-cli` (test builds it with `cargo build -p csearch-cli` via a session fixture).

- [ ] **Step 1: Write the test** `test_python_lines_match_cli_output`: for (a) an expression search, (b) a statement search `... (assign ?l ?r) ...`, and (c) the `mul-two` rule file search, run the CLI (`-e SRC`, `--stmts`, `--rules`, `--`) and compare its `"{n} | {text}"` lines with the lines Python derives from the spans (line number = `src.count("\n", 0, start) + 1`, text from the source). Skip with a clear message only if `cargo` is absent.
- [ ] **Step 2: Run** `pytest tests -v`; fix any real divergence in the bindings (not the test).
- [ ] **Step 3: Run the whole suite:** `cargo test --workspace` and `pytest crates/csearch-py/tests` → both PASS.
- [ ] **Step 4: Update docs.** Replace the body of roadmap §4 with a pointer to `2026-12-13-python-bindings-design.md`.
- [ ] **Step 5: Commit** `add CLI parity test and update roadmap`.

---

## Self-review notes

- Spec coverage: `from_source` (T2), thin-mirror API (T3, T4), char offsets (T2, tested T3), exception hierarchy (T2), abi3/maturin/`Bound` (T1), CLI parity done-check (T5). `.pyi` stubs and `__repr__`s are left to the builder per the spec.
- My calls beyond the spec: mixed layout (`csearch._native` re-exported by `csearch`) so item 5 can add Python code without restructuring; `extension-module` set via maturin so `cargo test --workspace` keeps linking; `add_rules(list[dict])` routed through JSON for one validation path.
