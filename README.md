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
C source ─source_rewrite→ C source + span map ─TreeCParser→ treecparser AST ─translate→ CAst ─fold→ CAst (constants folded) ─subset→ RecExpr + SpanTree ─load→ e-graph ─search→ matches + spans
```

| Stage | Module (`csearch-core/src`) | Role |
|---|---|---|
| 0 | `source_rewrite/` | C text → C text. Built-in ast-grep rules (YAML under `rules/`) desugar `+=`, `i++;`, `for`, `do`-`while`, value-position `++`/`--` and comma statements, in fixed phases. A `SpanMap` takes spans in the rewritten text back to the original; `LoweredUnit::remap_spans` applies it, so every reported span is in the source the user wrote. The rules are internal: there is no way to add or change them from the CLI or Python |
| Parse | `treecparser` (dependency) | C source → tree-sitter CST → `treecparser::ast::Kind` |
| 1 | `translate/` | `Kind` → CAst. Translation only; unmodelled constructs become `Unsupported`, never dropped |
| 2 | `fold.rs` | CAst → CAst. Constant folding: `+ - * / % << >>` over integer literals become one literal (`1 + 1` is stored as `2`); anything undefined or overflowing is left as written. `pipeline.rs` chains the stages |
| 3 | `subset/` | CAst → `RecExpr<CSubset>` and `SpanTree`. The only lossy stage: a function it cannot lower is skipped and reported |
| Search | `codebase/` | `CodeBase::load` builds the e-graph with a span on every class; `search_expr` and `search_statements` match S-expression patterns and return the source spans |

`cast/` is not a stage: it holds the tree the stages pass between, plus a printer (`print.rs`) and a tree dump (`dump.rs`).

Details: the design record [`CST_TO_CAST_PLAN.md`](docs/CST_TO_CAST_PLAN.md), the dated progress log [`CST_TO_CAST_STATUS.md`](docs/CST_TO_CAST_STATUS.md), and [`TREECPARSER_FRONTEND.md`](docs/TREECPARSER_FRONTEND.md). Per-feature designs and plans are in `docs/superpowers/{specs,plans}/`.

## Design Diagrams

The SAME rules design: a Python front end drives the Rust core, which owns normalization and the e-graph search.

### Sequence

```mermaid
sequenceDiagram
    actor U as User
    participant P as Python
    participant R as Rust
    participant E as Search (EGraph)

    U->>P: Code, Pattern, Rewrite Rules (.yml)

    rect rgb(240, 244, 255)
        Note over P: Process Rules
        P->>P: Validate Rules
        P->>P: Compile Rules
    end

    rect rgb(240, 255, 244)
        Note over P,R: Process Pattern
        P->>P: Mark Pattern
        P->>R: Marked Pattern
        R->>R: Translate + Normalize
        R-->>P: Normalized Pattern
        P->>P: Generate Pattern
    end

    rect rgb(255, 248, 235)
        Note over P,E: Process Code
        P->>R: Code
        R->>R: Translate + Normalize + Subset
        R->>E: Lowered Unit
    end

    rect rgb(250, 240, 255)
        Note over P,E: Search
        P->>E: Processed Rewrite Rules
        E->>E: Apply Rewrites
        P->>E: Processed Pattern
        E->>E: search_expr / search_statement
        E-->>P: Match / Statement Match (Spans)
    end

    P-->>U: List of Spans
```

Source: [`sequence-chart.mmd`](docs/diagrams/sequence-chart.mmd).

### Dataflow

Rust side:

![Rust dataflow](docs/diagrams/rust-dataflow.jpg)

Python side:

![Python dataflow](docs/diagrams/python-dataflow.jpg)

### Classes

Codebase:

![Codebase classes](docs/diagrams/classes-codebase.jpg)

IR:

![IR classes](docs/diagrams/classes-ir.jpg)

Dependencies:

![Class dependencies](docs/diagrams/classes-dependencies.jpg)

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

**Constant folding.** The source is folded before it reaches the e-graph, so `c = 1 + 1;` is stored, and found, as `c = 2;`. A pattern written in C and compiled with `compile_expr_pattern` / `compile_stmts_pattern` (the Python path) is folded the same way, so it agrees with the source. S-expressions given straight to the CLI or `search_expr`, and the sides of rewrite rules, are *not* folded: write ground arithmetic in them already folded (`2`, not `(add 1 1)`). Rules are meant for people who know the e-graph's representation.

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
