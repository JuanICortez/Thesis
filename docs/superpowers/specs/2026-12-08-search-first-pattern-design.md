# Search side: load a unit and match a first pattern (design)

Status: awaiting approval. Size: small (one slice, `crates/csearch-core`).

## Intent

Stage 3 produces a `LoweredUnit`. Nothing consumes it yet. This slice loads one
into an e-graph and answers the first queries: a simple assignment and a binary
operation. It proves load → match end to end, including the `Body` path.

## Goals

- `CodeBase::load(LoweredUnit)` builds an `EGraph<CSubset, CAnalysis>` and keeps
  the unit's `skipped`, `lowered` and `seen` reporting.
- Patterns are S-expressions over `CSubset`. This is the narrow waist of the
  whole system (see "Direction").
- Two entry points, explicit rather than guessed from the text:
  - `search_expr(pattern)`: plain e-matching, finds the shape in any e-class
    (`(add ?a ?b)`).
  - `search_statements(tokens)`: `PoSearcher` over `Body`, tokens may include
    `...` (`["(assign (var $x) ?v)", "..."]`).
- Tests run from C source through every stage, not from hand-built S-expressions.

## Non-goals

- Source locations (spans). Deferred by decision; `CAnalysis` span data stays empty.
- Any pattern front end (C snippet, YAML DSL). Not in this slice.
- Pattern normalization, holes through stage 2. Open, see "Direction".
- Rewrites / `rewrite.rs` / `context_rewrites.rs`.

## Approaches

- **A. S-expression patterns straight onto the e-graph (chosen).** Smallest;
  proves the matcher before anything is built on it.
- B. A plus spans: needs span-to-class plumbing; deferred by the user.
- C. C-snippet patterns through the pipeline: needs the undecided `?x` meaning
  in stage 2; deferred.

## Direction (decided with the user, 2026-12-08)

The Rust crate takes patterns as S-expressions; the Python library owns the
user-facing front ends (C snippet, YAML DSL, ...) and translates to them. A
pattern should still be normalized like code, so normalization stays in Rust:
a later `compile_pattern` takes C-with-holes through stages 1–3 and returns an
S-expression; Python never re-implements a stage. Whether the DSL gets the
same normalization or targets S-expressions directly is **undecided**, waiting
on the DSL's shape.

## Calls made by me (check these)

- Result types wrap the fork's: `search_statements` returns `PoMatch`es as is;
  `search_expr` returns the class and substitution. No csearch-specific `Match`
  until spans exist, since its shape depends on them.
- Parse errors surface as `Result`, never a panic.
- `?x` is a pattern variable (matches a class); `$x` is a slot (binder). Taken
  from the fork's tests.

## Left to the builder

Module layout inside `codebase.rs`, error type naming, the exact test corpus
(at least: assignment found, assignment absent, binary op found nested inside
an assignment, repeated `?v` requires the same class, `...` skips statements).
