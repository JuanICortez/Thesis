# Thesis — Semantic Code Search for C

A semantic code-search tool for C, built on slotted e-graphs. Rust core with a CLI for metrics work and PyO3 bindings as the eventual primary distribution.

## Repository Structure

```
csearch/                              ← repo root, Cargo workspace
├── Cargo.toml                        ← [workspace] members = [...]
├── README.md
├── crates/
│   ├── slotted-egraphs/              ← vendored fork
│   ├── csearch-core/                 ← Rust library: language, analyses, search API
│   ├── csearch-cli/                  ← thin Rust binary for metrics / ad-hoc use
│   └── csearch-py/                   ← PyO3 bindings (cdylib + maturin)
└── examples/
    └── c-samples/                    ← small .c files for tests + benches
```

## Pipeline

```
C source ─TreeCParser→ treecparser AST ─translate→ CAst ─normalize→ CAst (simplified) ─subset→ RecExpr + SpanTree ─load→ e-graph ─search→ matches + spans
```

| Stage | Module (`csearch-core/src`) | Role |
|---|---|---|
| Parse | `treecparser` (dependency) | C source → tree-sitter CST → `treecparser::ast::Kind` |
| 1 | `translate/` | `Kind` → CAst. Translation only; unmodelled constructs become `Unsupported`, never dropped |
| 2 | `normalize/` | CAst → CAst. Meaning-preserving (for search) rewrite passes, one per file, listed in `PASSES` |
| 3 | `subset/` | Normalized CAst → `RecExpr<CSubset>` and `SpanTree`. The only lossy stage: a function it cannot lower is skipped and reported |
| Search | `codebase/` | `CodeBase::load` builds the e-graph with a span on every class; `search_expr` and `search_statements` match S-expression patterns and return the source spans |

`cast/` is not a stage: it holds the tree the stages pass between, plus a printer (`print.rs`) and a tree dump (`dump.rs`).

Details: the design record [`CST_TO_CAST_PLAN.md`](docs/CST_TO_CAST_PLAN.md), the dated progress log [`CST_TO_CAST_STATUS.md`](docs/CST_TO_CAST_STATUS.md), and [`TREECPARSER_FRONTEND.md`](docs/TREECPARSER_FRONTEND.md). Per-feature designs and plans are in `docs/superpowers/{specs,plans}/`.

## Usage

The CLI takes a C file (or inline source with `-e`) and an S-expression pattern, and prints the matching lines:

```bash
# one expression pattern
cargo run -p csearch-cli -- examples/c-samples/basic.c '(add ?a ?b)'

# inline source
cargo run -p csearch-cli -- -e 'int f(int a, int b) { return a + b; }' '(add ?a ?b)'

# a sequence of statements; `...` skips any number of statements
cargo run -p csearch-cli -- --stmts file.c '...' '(assign ?x ?y)' '...'
```

A pattern is matched on meaning, not text, and each match reports the source spans of the code it matched.

## Status

Working: the three-stage pipeline, expression and statement search with spans, and the CLI.

Not done yet (the full log is in [`CST_TO_CAST_STATUS.md`](docs/CST_TO_CAST_STATUS.md)):

- `compile_pattern`: writing patterns in C instead of S-expressions. Blocked on how ground equivalences (`1 + 1 = 2`) differ from schematic ones (`x * 2 = x + x`).
- A user-selected rewrite rule set. Equivalences are opt-in rules, not normalization passes, and none exist yet.
- The Python bindings: `csearch-py` is a stub that only exports `__version__`.
- Stage 1 gaps: string constants, floats, `&&`/`||`, `switch`, a bare `{ .. }` block as a statement (`flatten_blocks` waits on it), and pointer stores as effects.
- An evaluation over a real corpus (what share of functions lower without `Unsupported`).

## Building

```bash
# Build Rust library
cargo build -p csearch-core

# Build CLI
cargo build -p csearch-cli

# Build Python bindings
cd crates/csearch-py
maturin develop
```

## Milestones

- **M1** — Library upstreams (MultiBind, semantic_search, spans) — done
- **M2** — csearch-core skeleton — done
- **M3** — C lowering pipeline — done
- **M4** — CodeBase API + CLI — done for S-expression patterns; C-syntax patterns (`compile_pattern`) pending
- **M5** — PyO3 bindings — not started
