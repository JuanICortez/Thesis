# Python bindings (roadmap item 4)

_2026-12-13. Supersedes §4 of `2026-12-10-roadmap-design.md`, which predates the
rule format, the analysis flag and `compile_*_pattern`._

## Intent

A thin PyO3 layer over `csearch-core` so Python can go from C source to spans.
It exists so the Python front end (item 5) has a stable base. Python owns
surface syntax (`_`, `?a`, `...`); Rust owns the pipeline.

## Goals

- `CodeBase.from_source` runs stages 1–3 and loads the e-graph in one call.
- Every Rust entry point the CLI uses is reachable from Python with plain data.
- Same spans as the Rust CLI for the same input, in character offsets.
- One abi3 wheel built with maturin.

## Non-goals / anti-goals

- No per-stage handles (`translate`, `normalize`, `lower`); added later if wanted.
- No surface syntax in Rust or in the bindings (no wildcard or `...` parsing).
- No Python callbacks into Rust analyses.
- No `search(pattern_object)` dispatch; that is optional sugar for item 5.

## Approaches

- **A. Thin mirror (chosen).** One function or method per Rust entry point.
- B. Opaque `Pattern` plus `cb.search(pat)`. Rejected: Python could not edit
  items between compile and search, pushing `(var $slot)` → `?name` into Rust.
- C. A plus a pure-Python `search(pat)` wrapper. Deferred to item 5.

## API

```python
cb = csearch.CodeBase.from_source(src, materialize_constants=False)
cb.add_rules(rules)            # list[dict] (RuleSpec fields)
cb.add_rules_file(path)        # JSON file holding a list of rules
report = cb.saturate(node_limit=100_000, iter_limit=30, time_limit=60.0)
pat = csearch.compile_expr_pattern("a + b")     # CompiledPattern(items, binders)
pat = csearch.compile_stmts_pattern("x = 1;")
cb.search_expr(sexpr)          # -> list[Match]            Match.spans: list[(start, end)]
cb.search_statements(items)    # -> list[StatementMatch]   .spans: list[list[(start, end)]]
cb.skipped; cb.lowered; cb.seen; cb.rule_count
```

`saturate` returns a report object (stop reason, iterations, node count). A
limit stop leaves a usable graph and is reported, not raised.

## Calls made by Claude (Juan agreed 2026-12-13)

- **Spans** are character offsets into the source passed to `from_source`;
  `CodeBase` keeps the source and converts from Rust byte offsets.
- **Errors:** `csearch.CSearchError` base with `PatternError`, `RuleError`,
  `SearchError`, `SaturateError` subclasses carrying the Rust message. An
  abandoned saturation makes later searches raise `SearchError`.
- **pyo3:** `Bound` API on a current version from the local registry (0.29 or
  0.30, whichever builds), `abi3-py38`.
- **Tests:** pytest; the done-check compares spans with `csearch-cli` output on
  the same input.

## Constraints

- Rule format is `RuleSpec`/JSON as built in item 1; Python builds the data.
- `maturin` and `pytest` are not installed; setup uses a virtualenv under `.tmp/`.

## Left to the builder

Exact class layout, `__repr__`s, `.pyi` stubs, how rules reach Rust (dicts →
`RuleSpec` directly vs. through JSON text), and the pytest fixtures.
