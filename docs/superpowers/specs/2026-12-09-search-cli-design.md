# Search CLI — design (short)

Date: 2026-12-09. Status: approved by Juan (approach and design), with `clap` chosen for argument parsing.

## Intent

A command-line tool to run the search side by hand: pass a C program (file or string) and an
S-expression pattern, and see which source lines match. It is a quick way to test patterns and
to show the project; it is not a product surface.

## Goals

- Load C from a file path or from `-e <code>`.
- Search with an expression pattern (`search_expr`) or a statement pattern (`search_statements`).
- Print each match's source lines, with line numbers and the original text.
- Report skipped/unsupported constructs on stderr so a silent miss is explainable.

## Non-goals

- No line:column output, colour or JSON.
- No rule saturation (the stub's TODO mentions it; the search tests run on the unsaturated graph).
  Add it when rewrite rules are wanted in the demo.
- No changes to `csearch-core`.

## Usage

```
csearch-cli prog.c '(add ?a ?b)'
csearch-cli -e 'int f(int a,int b){return a+b;}' '(add ?a ?b)'
csearch-cli prog.c --stmts '...' '(assign ?l ?r)' '...'
```

In `--stmts` mode every positional argument after the source is one token (`...` or an
S-expression), passed to `search_statements` as given.

## Output

```
2 matches
  3 |     c = a + b;
  7 |     return x + 1;
```

- A span covering several lines prints every line it covers; lines are de-duplicated per match.
- A match with several spans (shape-sharing) prints all of them, in source order.
- A statement match has one span list per non-`...` token; each token's lines print in token order.
- Zero matches print `0 matches`.
- Skipped functions and unsupported constructs go to stderr.
- Exit code: 0 on success (even with zero matches), non-zero on a bad pattern, unreadable file, or bad arguments.

## Approaches

1. **`clap` derive (chosen by Juan).** `--help`, usage errors and the `-e`/file exclusivity come for free; one new dependency.
2. Hand-rolled parsing (my first proposal). No dependency, but hand-written usage errors. Rejected by Juan in favour of `clap`.

## Design

- `csearch-cli` gains `clap` (v4, `derive`) and a `lib.rs` so the logic is testable apart from `main`.
- Arguments: source is either a positional file path or `-e/--expr <code>` (mutually exclusive, one required);
  `--stmts` switches the remaining positionals from one expression pattern to a token list.
- Pipeline: `build_translation_unit` → `normalize` → `lower_translation_unit` → `CodeBase::load`, then search.
- A pure function maps `&[Span]` over the source to `(line number, line text)` rows. Unit tests: single line,
  multi-line span, duplicate spans, span on the last line with no trailing newline, empty source.
- `main` only parses arguments, wires the pipeline and prints; errors from `SearchError` and I/O print to stderr.

## Left to the builder

- Exact clap attribute layout and help text.
- Line-number column width and padding.
- Whether the "skipped" report prints a count line or lists each skipped function (list is fine).
