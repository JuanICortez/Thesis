# Python Front End Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `csearch` Python package where C-style patterns and rewrite rules search a C file, from Python and from a shell.

**Architecture:** Python modules over the existing `csearch._native` bindings: `patterns.py` turns C-with-holes into the S-expressions Rust searches, `rules.py` holds `Rule` (C sides) and `load_rules`, `searcher.py` owns a `CodeBase`, `results.py` turns character offsets into line, column and text, `cli.py` prints the Rust CLI's output. The rule-file DSL is a stub (`dsl/`).

**Tech Stack:** Python >= 3.12, pytest, maturin (existing), argparse. No PyYAML yet.

**Spec:** `docs/superpowers/specs/2026-12-13-python-front-end-structure-design.md` (DSL form A decided 2026-12-22).

## Global Constraints

- Python 3.12 and later (abi3 floor, raised from 3.9 on 2026-12-22); standard library only outside `dsl/`.
- No surface syntax and no pipeline stage re-implemented in Python: patterns reach Rust only through `compile_expr_pattern` / `compile_stmts_pattern`.
- Single-threaded; `CodeBase` is unsendable.
- User errors surface as `csearch.CSearchError` subclasses; the CLI prints `error: <message>` to stderr and exits 1, never a traceback.
- Rules use `?name` variables only; `_` is rejected in rule sides; `...` only in `search_stmts` patterns.
- No whole-function patterns, no statement-level rule sides (a rule side is one expression).
- Code style (Juan's CLAUDE.md): a docstring says only what the function does; comments at most 2 lines and only for hard-to-follow code.
- Work on a new branch `python-front-end` off main; temporary files go in `.tmp/` of the session folder, never `/tmp`.
- Run tests with `cd crates/csearch-py && maturin develop && python -m pytest tests -v` in an environment that has `maturin` and `pytest`.

## Review Focus

- A pattern with `...` given to `search` (expression): a `PatternError`, not a crash.
- `_x`, `a_`, `__x` are ordinary identifiers; only a whole `_` is a wildcard.
- `?x`, `_` or `...` inside a string or character literal of a pattern are left alone. Comments in patterns are not supported (Juan, 2026-12-22).
- A pattern containing the reserved prefix `__csearch_`: rejected with a clear error.
- A source where every function is skipped, an empty pattern, and non-ASCII source before the match: empty list, `PatternError`, and correct line and column respectively.

## Open call (mine, change it if you disagree)

The compiler erases local names into slots, so a bare identifier in a pattern (`x + 2`) can only be a variable. `patterns.py` treats a bare identifier exactly like `?x`: same name, same variable. `?x` is the explicit spelling; `_` is the only way to say "don't care".

## File Structure

```
crates/csearch-py/python/csearch/
  __init__.py     modify: public API
  __main__.py     create: python -m csearch
  patterns.py     create: Task 1-2
  results.py      create: Task 3
  rules.py        create: Task 4
  dsl/__init__.py create: Task 4 (stub)
  searcher.py     create: Task 5
  cli.py          create: Task 6
crates/csearch-py/tests/  one test_<module>.py per module
```

---

### Task 1: Pattern tokenizer

**Files:**
- Create: `crates/csearch-py/python/csearch/patterns.py`
- Test: `crates/csearch-py/tests/test_patterns_tokens.py`

**Interfaces:**
- Produces: `substitute(text: str, allow_ellipsis: bool) -> str` (C text with `_` -> `__csearch_w<N>`, `...` -> `__csearch_ellipsis();`, `?name` -> `name`); constants `PREFIX = "__csearch_"`, `ELLIPSIS = "__csearch_ellipsis"`, `WILDCARD = "__csearch_w"`. Raises `csearch.PatternError` (from `_native`) for a reserved prefix in the input, a `...` when not allowed, or an empty pattern.

- [ ] **Step 1: Write the failing tests** in `test_patterns_tokens.py`, one per line of the Review Focus plus:
  - `substitute("_ + 2", False) == "__csearch_w0 + 2"`; two `_` give `w0` and `w1`.
  - `substitute("?a + ?a", False) == "a + a"`.
  - `substitute("x = ?v; ...", True) == "x = v; __csearch_ellipsis();"`.
  - `substitute("_x + a_", False) == "_x + a_"`.
  - `substitute('f("?x _ ...", \'_\')', False)` is unchanged.
  - `substitute("a ...", False)` raises `PatternError`; `substitute("__csearch_w0", False)` and `substitute("   ", False)` raise `PatternError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_patterns_tokens.py -v`; expect FAIL (module missing).
- [ ] **Step 3: Implement `substitute`** as a single left-to-right scan that skips `"` strings and `'` literals (honouring backslash escapes), and recognises identifiers by `[A-Za-z_][A-Za-z0-9_]*`; `?` directly followed by an identifier drops the `?`; the identifier `_` alone is a wildcard.
- [ ] **Step 4: Run** the same command; expect PASS.
- [ ] **Step 5: Commit** `git add crates/csearch-py/python/csearch/patterns.py crates/csearch-py/tests/test_patterns_tokens.py` ("Add pattern tokenizer").

### Task 2: Pattern compilation

**Files:**
- Modify: `crates/csearch-py/python/csearch/patterns.py`
- Test: `crates/csearch-py/tests/test_patterns.py`

**Interfaces:**
- Consumes: `substitute`, `ELLIPSIS`, `WILDCARD` (Task 1); `csearch._native.compile_expr_pattern(fragment) -> CompiledPattern(items: list[str], binders: list[tuple[str, str]])`, `compile_stmts_pattern` likewise. A binder is `(slot, identifier)` and the printed use of a slot is `(var <slot>)`.
- Produces: `compile_expr(text: str, *, wildcards: bool = True) -> str` (one S-expression for `CodeBase.search_expr`); `compile_stmts(text: str) -> list[str]` (tokens for `CodeBase.search_statements`, `...` elements are the token `"..."`). `wildcards=False` makes `_` a `PatternError` (used by rules in Task 4).

- [ ] **Step 1: Write the failing tests** in `test_patterns.py` against `csearch.CodeBase.from_source(SAMPLE)` with the `SAMPLE` of `tests/test_search.py`:
  - `cb.search_expr(compile_expr("?a + ?b"))` finds the text `"a + b"`; `compile_expr("_ + _")` finds it too; `compile_expr("?a + ?a")` finds nothing in `SAMPLE`.
  - `compile_stmts("?l = ?r; ...")` returns a list ending in `"..."` and `cb.search_statements` on it returns a match whose spans slice to `"c = a + b"`.
  - `compile_expr("a +")` and `compile_expr("...")` raise `PatternError`; `compile_expr("_ + 2", wildcards=False)` raises `PatternError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_patterns.py -v`; expect FAIL.
- [ ] **Step 3: Implement both functions**: `substitute`, call the native compiler, then for each binder replace `(var <slot>)` by `?<identifier>` and replace `(call <ELLIPSIS>)` by `...` in every item. Probe first that `?__csearch_w0` is accepted by `search_expr`; if the S-expression reader rejects it, map the wildcard binders to `?w0`, `?w1`, ... instead and note it in the docstring.
- [ ] **Step 4: Run** the tests; expect PASS. Also run `python -m pytest tests -v` to confirm the existing tests still pass.
- [ ] **Step 5: Commit** both files ("Compile C patterns to S-expressions").

### Task 3: Results

**Files:**
- Create: `crates/csearch-py/python/csearch/results.py`
- Test: `crates/csearch-py/tests/test_results.py`

**Interfaces:**
- Produces: frozen dataclasses `Span(start: int, end: int, line: int, column: int, text: str)` (character offsets; `line` and `column` 1-based, of `start`); `Match(spans: list[Span])`; `StatementMatch(elements: list[list[Span]])` with property `spans -> list[Span]` (all elements flattened). Functions `make_spans(src: str, pairs: list[tuple[int, int]]) -> list[Span]`, `make_match(src, native) -> Match`, `make_statement_match(src, native) -> StatementMatch` where `native` is a `_native.Match` / `_native.StatementMatch`. An element with no span keeps an empty list.

- [ ] **Step 1: Write the failing tests:** `make_spans("ab\ncd", [(3, 5)])` gives `Span(3, 5, 2, 1, "cd")`; the same on `"é\nx"` with a non-ASCII first line and on `"\r\nx"`-style CRLF text gives the right line and column; a `StatementMatch` built from `[[(0, 1)], []]` has `.spans` of length 1 and `elements[1] == []`.
- [ ] **Step 2: Run** `python -m pytest tests/test_results.py -v`; expect FAIL.
- [ ] **Step 3: Implement** the three dataclasses and helpers; line = count of `"\n"` before `start` plus 1, column = `start` minus the index after the previous `"\n"`, plus 1.
- [ ] **Step 4: Run** the tests; expect PASS.
- [ ] **Step 5: Commit** ("Add match and span results").

### Task 4: Rules

**Files:**
- Create: `crates/csearch-py/python/csearch/rules.py`, `crates/csearch-py/python/csearch/dsl/__init__.py`
- Test: `crates/csearch-py/tests/test_py_rules.py`

**Interfaces:**
- Consumes: `compile_expr(text, wildcards=False)` (Task 2).
- Produces: dataclass `Rule(name: str, lhs: str, rhs: str, when: dict | None = None, lhs_tag: str | None = None, rhs_tag: str | None = None)` with `Rule.to_native() -> dict` (the Rust form `{name, lhs, rhs, lhs_tag?, rhs_tag?, when?}`, sides compiled to S-expressions, absent options omitted); `load_rules(path: str | os.PathLike) -> list[dict]` (`.json` read as the Rust form; any other extension calls `dsl.load(path)`); `dsl.load(path) -> list[Rule]` which in this plan raises `RuleError("no rule file format is available for <suffix>")`.

- [ ] **Step 1: Write the failing tests:** `Rule("mul-two", "?a * 2", "?a + ?a").to_native()["lhs"]` equals `compile_expr("?a * 2", wildcards=False)`; a rule built that way, added to a `CodeBase` and saturated, makes `(add ?a ?b)` find `x * 2` in `"int f(int x) { return x * 2; }"`; `Rule("r", "_ * 2", "?a")` `.to_native()` raises `PatternError`; `load_rules("x.json")` returns the parsed list; `load_rules("x.yaml")` raises `RuleError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_py_rules.py -v`; expect FAIL.
- [ ] **Step 3: Implement** `Rule`, `load_rules` and the `dsl` stub. `when` is passed through untouched (Rust validates it).
- [ ] **Step 4: Run** the tests; expect PASS.
- [ ] **Step 5: Commit** ("Add Rule objects and rule-file loading").

### Task 5: Searcher

**Files:**
- Create: `crates/csearch-py/python/csearch/searcher.py`
- Test: `crates/csearch-py/tests/test_searcher.py`

**Interfaces:**
- Consumes: `compile_expr`, `compile_stmts` (Task 2); `make_match`, `make_statement_match` (Task 3); `Rule`, `load_rules` (Task 4); `_native.CodeBase` methods `from_source`, `search_expr`, `search_statements`, `add_rules(list[dict])`, `saturate(node_limit, iter_limit, time_limit) -> SaturationReport`, getters `lowered`, `seen`, `skipped`, `rule_count`.
- Produces: class `Searcher` with `Searcher.from_source(src: str)`, `Searcher.from_file(path)` (reads UTF-8; a missing file raises `OSError`), `add_rules(rules)` (a path, a `Rule`, a dict in the Rust form, or an iterable of Rule / dict), `saturate(node_limit=100_000, iter_limit=30, time_limit=60.0) -> SaturationReport`, `search(pattern: str) -> list[Match]`, `search_stmts(pattern: str) -> list[StatementMatch]`, read-only `lowered`, `seen`, `skipped`, `rule_count`, `source`. Defaults equal the native ones.

- [ ] **Step 1: Write the failing tests:** the `SAMPLE` source: `search("?a + ?b")` returns one `Match` whose span has `text == "a + b"`, `line == 3`; `search_stmts("?l = ?r; ...")` finds `"c = a + b"`; a `Rule` added with `add_rules`, then `saturate()`, makes the other form findable; `add_rules` of a dict list and of a `.json` path give the same result; a source whose only function is skipped (`"int g() { goto end; end: return 1; }"`) gives `search("_ + _") == []`; non-ASCII text before the match keeps correct line and column; `search("...")` raises `PatternError`.
- [ ] **Step 2: Run** `python -m pytest tests/test_searcher.py -v`; expect FAIL.
- [ ] **Step 3: Implement `Searcher`**; keep the source text and pass it to the result helpers. Dicts go to the native `add_rules` as they are; `Rule` objects go through `to_native()`; a path goes through `load_rules` first.
- [ ] **Step 4: Run** the tests; expect PASS.
- [ ] **Step 5: Commit** ("Add Searcher").

### Task 6: Command line

**Files:**
- Create: `crates/csearch-py/python/csearch/cli.py`, `crates/csearch-py/python/csearch/__main__.py`
- Modify: `crates/csearch-py/pyproject.toml` (add `[project.scripts]` with `csearch = "csearch.cli:main"`)
- Test: `crates/csearch-py/tests/test_py_cli.py`

**Interfaces:**
- Consumes: `Searcher` (Task 5), `Match.spans` (Task 3).
- Produces: `main(argv: list[str] | None = None) -> int` (the exit code). Usage: `csearch FILE PATTERN`, or `csearch -e SRC PATTERN`; flags `--stmts`, `--rules FILE` (repeatable), `--node-limit N`, `--iter-limit N`, `--time-limit SECONDS`. stdout is `N match(es)` (`match` when N is 1) then, per match, the rows `{n:>width} | {text}` for every 1-based line any span touches (once each, in line order, `width` the digit count of the line count) and a blank line. Matches with no span are dropped before counting. Saturation runs only when `--rules` is given; a non-`saturated` stop prints `warning: saturation stopped at <reason> after <iterations> iterations (<nodes> nodes); matches may be missing` to stderr; each skipped item prints `skipped <name>: <error>` to stderr. Errors print `error: <message>` and return 1.

- [ ] **Step 1: Write the failing tests** with `capsys` and `main([...])`: expression search on `SAMPLE` via `-e` prints `"1 match\n3 |     c = a + b;\n\n"`; `--stmts "?l = ?r; ..."` prints a line containing `c = a + b;`; `--rules` with a `.json` of the `mul-two` rule makes `?a + ?b` print `2 |     return x * 2;` for `"int f(int x) {\n    return x * 2;\n}\n"`; a bad pattern (`"a +"`) returns 1 with `error:` on stderr and no traceback; a missing file returns 1. Then add the parity test: a table of `(C pattern, S-expression pattern)` pairs, run the Rust binary `target/debug/csearch-cli` (build with `cargo build -q -p csearch-cli`, skip if `cargo` is missing, as `tests/test_cli_parity.py` does) with the S-expression and compare stdout with the Python CLI's for the C pattern.
- [ ] **Step 2: Run** `python -m pytest tests/test_py_cli.py -v`; expect FAIL.
- [ ] **Step 3: Implement `main`** with argparse (positionals `args` with `nargs="+"`; with `-e` the only positional is the pattern, otherwise `[file, pattern]`); render rows with the same line-touching rule as `render` in `tests/test_cli_parity.py`.
- [ ] **Step 4: Run** the tests; expect PASS.
- [ ] **Step 5: Commit** ("Add the Python command line").

### Task 7: Public API and docs

**Files:**
- Modify: `crates/csearch-py/python/csearch/__init__.py`, `README.md`
- Test: `crates/csearch-py/tests/test_public_api.py`

**Interfaces:**
- Produces: `csearch.Searcher`, `Match`, `StatementMatch`, `Span`, `Rule`, `load_rules`, `CSearchError`, `PatternError`, `RuleError`, `SearchError`, `SaturateError`, `SaturationReport`, plus everything `_native` already exports (`CodeBase`, `compile_*_pattern`, `__version__`) so the existing tests keep passing.

- [ ] **Step 1: Write the failing test:** every name above is importable from `csearch`, and `python -m csearch -e "int f(int a){return a+2;}" "?x + 2"` (via `subprocess`, `sys.executable`) exits 0 and prints `1 match`.
- [ ] **Step 2: Run** `python -m pytest tests/test_public_api.py -v`; expect FAIL.
- [ ] **Step 3: Rewrite `__init__.py`** to keep the `_native` star import and add the Python exports; add a short "Python" section to `README.md` (usage example of `Searcher`, the three pattern forms, the CLI line) and mark the Python front end as done in the Milestones list except the DSL file format.
- [ ] **Step 4: Run** `python -m pytest tests -v`; expect all PASS.
- [ ] **Step 5: Commit** ("Expose the Python front end").

---

## Self-review notes

- Spec coverage: patterns (T1-2), rules with `?x` only and `.json` (T4), `Searcher` API (T5), results (T3), CLI with parity (T6), packaging and public API (T7). Deliberately not built: the YAML DSL (stub), PyYAML, `.pyi` stubs (left to the builder).
- `Searcher.from_file` and `source` are additions to the spec's API, forced by `CodeBase` having no `from_file` and by results needing the text.
- `StatementMatch` is a new name for the spec's "statement match"; `Match` stays the expression match.
