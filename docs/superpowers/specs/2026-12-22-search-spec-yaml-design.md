# Search spec: one YAML file describes a run

_2026-12-22. Builds on `2026-12-13-python-front-end-structure-design.md` (DSL form A) and the class refactor of the same day. Status: draft for Juan's approval._

## Intent

Today a run is assembled piece by piece: `Command` reads flags, loads, saturates and searches in separate steps, and rules and patterns reach `Searcher` by different routes. One `SearchSpec` object, built from a YAML file or from the flags, replaces that with a single path. The YAML is also the rule DSL: the open "file syntax" item of the structure spec is settled here (C sides, `?x`, option A).

## Goals

- A YAML file with four sections (`config`, `source`, `pattern`, `rules`) describes everything one run needs.
- `SearchSpec` is the only input to the processing code; `SearchSpec.run()` does load, rules, saturation and search.
- The command-line flags keep working and build the same `SearchSpec`; there is one processing path.
- Errors name the part of the file at fault (`rules[0].lhs`, `pattern`).

## Non-goals / anti-goals

- No second processing path for flags versus YAML.
- No change to what is printed: same rows, same warnings, same exit codes.
- Not built: a YAML file holding only rules (`--rules x.yml`); `--rules` stays `.json`. Several patterns in one file. `sexpr:` escape hatch. Condition syntax beyond the Rust `{condition, args}` mapping.

## The file

```yaml
config:                        # optional; each key optional
  node-limit: 100000
  iter-limit: 30
  time-limit: 60
source:                        # exactly one of the two
  filepath: fw.c               # relative to the YAML file's folder
  # embedded: |
  #   int f(int x) { return x * 2; }
pattern:                       # exactly one of the two
  statement: "?l = ?r; ..."
  # expression: "?a + ?b"
rules:                         # optional list
  - name: mul-two
    lhs: "?a * 2"
    rhs: "?a + ?a"
    when: {condition: nonzero, args: [a]}    # optional; lhs_tag / rhs_tag also optional
```

Multi-line text uses a YAML block scalar (`|`); the `"""` form in the first sketch is not YAML.

## Design

In `csearch/dsl/` (the only importer of PyYAML):

- `SearchSpec(source: Source, pattern: Pattern, rules: list[Rule], limits: Limits)`:
  - `SearchSpec.from_yaml(path)` reads and validates the file.
  - `SearchSpec.from_options(...)` is what the flags build.
  - `run() -> Outcome` loads a `Searcher`, adds the rules, saturates when rules exist, searches, and returns the `Searcher`, the span groups, and the saturation report (or `None`).
- `Source`: `Source.file(path)` or `Source.embedded(text)`; `load() -> Searcher`.
- `Limits(node_limit=100_000, iter_limit=30, time_limit=60.0)`, non-negative values only.
- `pattern` holds an existing `ExprPattern` (key `expression`) or `StatementPattern` (key `statement`); `Searcher.search` and `search_stmts` accept a `Pattern` object as well as text.
- `SpecError(CSearchError)`: unknown key, missing or doubled one-of, wrong type, unreadable file. Message form: `<path to the part>: <problem>`, for example `source: give exactly one of filepath and embedded`.
- The CLI keeps `Command` for argument parsing and printing only: `csearch --spec job.yml` or the existing flags; `--spec` cannot be combined with `-e`, `--stmts`, `--rules` or the limit flags (a usage error).

## Constraints

- Python >= 3.12; PyYAML is a new dependency, imported only inside `dsl/`.
- Rule sides are C expressions with `?name` variables (a side ending in `;` or `}` is one C statement; added 2026-12-27); `_` is rejected in rules; `when` is passed through to Rust, which validates it.
- User errors never produce a traceback (existing rule).

## Approaches

- **Flags and YAML on one path (chosen by Juan).** One `SearchSpec`, two ways to build it.
- YAML replaces the flags: simpler, but loses quick one-liners like `csearch -e "..." "?a + ?b"`.
- Keep the flags path as is and add YAML beside it: two processing paths, the thing Juan wants to remove.

## Decided by Juan (2026-12-22)

The four-section YAML design; `expression` / `statement` as the pattern keys instead of `kind` and `text`.

## My calls (change any)

- `--spec FILE` is the flag name, and mixing it with the other flags is an error.
- `filepath` is relative to the YAML file's folder, not the current folder.
- The `config` key names are hyphenated as in the sketch (`node-limit`).
- `SpecError` is defined in Python as a `CSearchError` subclass.

## Tests

pytest: a full file loads and `run()` finds the expected match; each section's errors name their part; flags and the equivalent YAML give identical output; `--spec` combined with other flags is a usage error; the Rust-parity tests keep passing.
