# 0002. Constants are folded before the e-graph, not computed by the analysis

- Status: accepted
- Date: 2026-12-21
- Supersedes: [0001](0001-constants-are-known-not-materialized.md)
- Design: `docs/superpowers/specs/2026-12-21-fold-constants-stage-design.md`

## Context

ADR 0001 kept a constant value in `CAnalysis` for every e-class (literals plus
`+ - * / % << >>` over known constants) and made materializing it as a `Num` node an
opt-in flag. That put a semantic evaluation inside the e-graph analysis, and the flag
traded span precision against value search: with it off, a search for `2` missed
`1 + 1`; with it on, a search for `(add ?a ?b)` also returned the span of a literal.

The pipeline is also being split into syntactic rewrites (`normalize`) and semantic
evaluation, so that compiler techniques can be added stage by stage.

## Decision

1. `fold_constants` (`crates/csearch-core/src/fold.rs`) is a CAst → CAst stage that runs
   after `normalize`. It folds `+ - * / % << >>` over `Int` operands bottom-up; a
   folded node keeps the span of the whole original expression.
2. It declines, leaving the expression as written, on overflow, division or remainder
   by zero, a shift outside `0..64`, and a left shift that loses set bits. It never
   narrows.
3. `CAnalysis` keeps the source spans and a literal-only constant: `Num(n)` gives
   `Some(n)`, every other node `None`. The `const` and `nonzero` rule conditions and
   the unsound-rule assertion in `merge` keep working.
4. `materialize_constants`, `CAnalysis::modify` and `CodeBase::load_with` are removed,
   along with the CLI flag `--materialize-constants` and the `from_source` option of
   the Python bindings.

## Consequences

- `1 + 1` in the source reaches the e-graph as `2`: a search for `(add ?a ?b)` no
  longer finds it, and a search for `2` finds it, with the span of the whole sum.
  This is the reverse of ADR 0001's default.
- Folding is part of compiling a pattern: C fragments (`compile_expr_pattern`,
  `compile_stmts_pattern`, which the Python side uses) go through the same pipeline as
  the source, so a ground `1 + 1` in one becomes `2`. Schematic parts (`x + 0`) still
  need rules.
- S-expression patterns used directly on the Rust side (the CLI, `search_expr`,
  `search_statements`) and rewrite-rule sides are **not** folded: `(add 1 1)` matches
  nothing, because the source holds `2`. They are for development, and rules are written
  by people who know the e-graph's representation, so ground arithmetic there must be
  written already folded. Decided by Juan, 2026-12-21.
- Folding uses `i64`, ignoring C integer width and signedness: `0u - 1u` folds to `-1`
  and `1 << 31` is not wrapped to 32 bits. Source and C patterns fold the same way, so
  matching stays consistent.
- A constant created by a user rule during saturation is not folded; accepted.
- Removing the CLI flag and the Python option is a breaking change to both.
- Spans stay precise: nothing is unioned with a folded value any more.

## Alternatives considered

- **Fold as the last entry of `PASSES`**: gets the contract tests for free but blurs
  the line between syntactic and semantic stages.
- **Keep folding in the analysis, flag or not**: rejected; it is what this removes.
