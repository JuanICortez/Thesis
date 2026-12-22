# Python front end: package structure (roadmap item 5)

_2026-12-13. Structure only. The rule DSL's form is **not decided** (pending Juan's
director); the structure isolates it in one module. Builds on the merged bindings
(`2026-12-13-python-bindings-design.md`)._

## Intent

Python is the product surface: someone who knows C but not the e-graph searches a
C file with C-style patterns and rewrite rules. Rust stays program manipulation
(`csearch._native`); Python owns all user-facing syntax and presentation.

## Goals

- `csearch.Searcher` wraps `_native.CodeBase`: load, add rules, saturate, search.
- Patterns are written in C with three additions: `_`, `?name`, and `...`.
- Results are plain data: text, line and column, never Rust objects.
- A Python command line, `csearch`, usable from a shell on a file or inline source.
- The rule DSL lives in one replaceable module; changing it touches nothing else.

## Non-goals / anti-goals

- No surface syntax in Rust (wildcards, `...`, DSL parsing stay in Python).
- No re-implementation of a pipeline stage in Python.
- No threading support (`CodeBase` is unsendable).
- No whole-function patterns yet (roadmap 3C needs fork work).
- No statement-level rewrite rules: a rule side is one expression pattern.
- Not designed here: the DSL's final syntax, YAML schema, condition syntax.

## Approaches

- **Packaging.** (A, chosen) One distribution `csearch`: Rust `_native` plus Python
  modules in the same package. (B) Two distributions, native and pure Python.
  Rejected: two wheels and release cycles for no gain at this scale.
- **Expression versus statement patterns.** (chosen) Two explicit methods, `search`
  and `search_stmts`, mirroring the Rust API. Rejected: one `search` that guesses
  from a trailing `;` or `...`, which can guess wrong.
- **CLI.** (chosen by Juan) A Python CLI now, so C-style patterns and the DSL are
  usable from a shell. Rejected: deferring it.

## Structure

```
crates/csearch-py/python/csearch/
  __init__.py     public API: Searcher, Match, Span, load_rules, Rule, errors
  _native         Rust: CodeBase, compile_expr_pattern, compile_stmts_pattern
  patterns.py     pattern text -> items for search_expr / search_statements
  rules.py        Rule data, rule-set checks, load_rules(path) dispatch
  dsl/            REPLACEABLE: rules file -> list[Rule]; only PyYAML importer
  searcher.py     Searcher: owns the CodeBase, rules, saturation, search
  results.py      Match and Span: character offsets -> text, line, column
  cli.py          argparse command line, `python -m csearch` and `csearch`
crates/csearch-py/tests/   pytest; one test module per python module
```

## Public API

```python
s = csearch.Searcher.from_file("fw.c")
s = csearch.Searcher.from_source(src)
s.add_rules("rules.yaml")            # path, or iterable of Rule / dict
report = s.saturate(node_limit=.., iter_limit=.., time_limit=..)
s.search("_ + 2")        -> list[Match]      # expression pattern
s.search_stmts("x = ?v; ...") -> list[Match] # statement pattern
s.skipped, s.lowered, s.seen, s.rule_count
```

`Match.spans` is a list of `Span(start, end, line, column, text)`. A statement match
keeps one span list per pattern element (exact shape left to the builder).

## Pattern text (patterns.py)

- `?name`: a named variable; every occurrence in one pattern means the same thing.
- `_`: an anonymous wildcard; each occurrence is a fresh variable that cannot be
  referred to (reserved identifier internally, `__w0`, `__w1`, ...).
- `...`: only in `search_stmts`; any number of statements, zero included, inside one
  body; order follows the dependency order, not text order; never crosses into a
  nested body. Internally the marker statement `__ellipsis();`.
- Flow: replace the three forms with reserved C identifiers, call
  `compile_expr_pattern` or `compile_stmts_pattern`, then replace `(var $slot)` by
  `?name` and `(call __ellipsis)` by `...` using the returned binders.
- Rules use `?name` only (the right side needs names to refer back to).

## Rules (rules.py and dsl/)

- `Rule`: name, left side, right side, optional condition, in the Rust dict form
  `{name, lhs, rhs, lhs_tag?, rhs_tag?, when?: {condition, args}}`; sides are
  S-expressions by the time they reach `_native`.
- `load_rules(path)`: `.json` is read as the Rust format directly (lowest form,
  always supported); any other extension goes to `dsl/`.
- `dsl/` produces `list[Rule]`. For form A (C sides) each side is compiled through
  `patterns.py`, so a rule side and a search pattern behave identically.
- Names must be unique across the `Searcher`; the Rust side enforces it.

### DSL form: A (decided 2026-12-22)

Juan chose **A**: C sides with `?x` variables, compiled through `patterns.py`.
Considered and not chosen: **B** S-expression sides in YAML, **C** rules built only
from Python code. First build: `Rule` objects and `.json` rule files; `dsl/` stays an
empty stub and PyYAML is not a dependency yet. Still open for the DSL file syntax:
whether an `sexpr:` escape hatch is allowed and how conditions are written
(`nonzero(x)`).

## CLI (cli.py)

- argparse; mirrors the Rust `csearch-cli`: `csearch FILE PATTERN...`, `-e SRC` for
  inline source, `--stmts`, `--rules FILE` (repeatable),
  `--node-limit`, `--iter-limit`, `--time-limit`.
- Output format identical to the Rust CLI: `N match(es)` then `{n} | {text}` rows,
  warnings and the load report on stderr, non-zero exit on error. Patterns are C
  (`_`, `?x`, `...`), not S-expressions; that is the point of the Python CLI.

## Constraints (mine unless marked)

- Python 3.12 and later (the bindings' abi3 floor, raised from 3.9 on 2026-12-22). PyYAML only inside `dsl/`.
- Single-threaded. Errors surface as `csearch.CSearchError` subclasses; the CLI
  prints the message and exits non-zero, never a traceback for a user error.
- Known accepted limits: very deep nesting crashes, large functions load slowly.

## Tests

pytest per module. Done when `patterns.py` round-trips `_`, `?a`, `...`; a rules file
loads and a search finds the rewritten form; and the Python CLI prints the same rows
as the Rust CLI for the same source (adapted to C-style patterns).

## Left to the builder

`Match` and statement-match exact fields, `__repr__`s, `.pyi` stubs, CLI help text,
how `...` is detected when it appears inside a string in a pattern.

## Pinned after the builder check

Answered by the code or earlier decisions:

- **Rule variables.** The Rust rule format takes `?name` in both sides and bare names
  in `when.args` (`"args": ["a"]`, no `?`). `patterns.py` substitutes `(var $slot)` by
  `?name` for rule sides exactly as for search patterns. Python does not re-check that
  every right-side variable is bound on the left: Rust does and raises `RuleError`
  naming the rule.
- **`N` in `{n} | {text}`** is the 1-based source line number, as in the Rust CLI; a
  match prints every line any of its spans touches, once each. CLI parity is checked by
  running the Rust CLI with the hand-written S-expression equivalent of each C-style
  pattern (a table of pattern pairs in the test), then comparing the output text.
- **Order of use.** `search` before `saturate` searches the unsaturated graph; limits
  default to the native ones (100000 nodes, 30 iterations, 60 s).

Mine (change any of them):

- **Pattern tokenizer.** `patterns.py` is a small C-aware tokenizer, not a regex over
  the whole text: it skips string and character literals (comments in patterns are not supported, Juan 2026-12-22), treats `_` as a
  wildcard only when it is a whole identifier (`_x`, `a_` are ordinary identifiers),
  and treats `?` followed directly by an identifier as a variable. The ternary
  operator cannot be a pattern anyway (the language has no conditional node).
- **Reserved names.** The internal identifiers use a prefix chosen so the pattern
  does not contain it; a pattern that already contains `__csearch_` is rejected with
  an error.
- **Statement matches.** One entry per pattern element, in order; an `...` element
  keeps an empty span list so indices line up with the pattern. Variable bindings are
  not part of a match.
- **Two kinds of rule input.** A `dict` passed to `add_rules` is the raw Rust form
  (S-expression sides, as in a `.json` file). A `Rule` object has C-style sides and is
  compiled through `patterns.py` by the `Searcher`. This assumes form A or C for the
  Python API; it does not depend on the file format.
