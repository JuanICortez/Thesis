# Constant folding as a pipeline stage

- Date: 2026-12-21
- Status: approved by Juan (short design)
- Supersedes: ADR 0001 (to be replaced by ADR 0002)

## Intent

Constant folding moves out of `CAnalysis` and becomes a CAst → CAst stage that runs
after `normalize`. The pipeline gets a clean split: `normalize` holds syntactic and scope
rewrites, the new stage holds semantic evaluation. The analysis gets simpler. Source and
pattern fragments are folded the same way, because both pass through the pipeline, which
closes most of the "ground vs schematic" open item.

This is the first step of a wider direction: borrow compiler techniques to ease the
processing of C code. Moving the syntactic passes to the Python side (spatch / ast-grep)
is a later, separate change and is not part of this one.

## Goals

- `fold_constants(unit: TranslationUnit) -> TranslationUnit` in a new `fold` module,
  a sibling of `normalize`.
- Fold the operators the analysis folds today: `+ - * / % << >>`, bottom-up over
  `Int` operands.
- A folded node becomes `ExprKind::Int` and takes the span of the whole original expression.
- Decline, leaving the expression as written, on overflow, division or remainder by
  zero, and a shift outside `0..64` or one that loses set bits (the current
  `checked_*` / `shift_left` / `shift_right` behaviour, reused).
- Same contract as a normalize pass: meaning-preserving for search, idempotent, never
  introduces `Unsupported`. The existing property tests are reused for it.
- Call sites chain the stage after `normalize`: CLI, Python bindings, pattern wrapping.
- `CAnalysis` keeps the span set and a **literal-only** constant: `Num(n)` gives
  `Some(n)`, every other node `None`. `const` and `nonzero` conditions and the
  unsound-rule assertion in `merge` keep working.
- Remove `materialize_constants`, `modify`, the arithmetic in `make`, the CLI
  opt-in and the Python binding option.
- Write ADR 0002 superseding ADR 0001.

## Non-goals

- Folding comparisons, `&&` and `||` (the analysis never did; C result type is not modelled).
- Dynamic folding: a constant produced by a user rule mid-saturation is not folded.
  Accepted by Juan.
- Constant propagation through variables.
- Moving any syntactic pass to Python.

## Constraints and consequences

- The CAst models no types, so arithmetic is `i64`; anything that would not fit is
  declined, never narrowed (see the numeric-representation trap).
- Search behaviour flips relative to ADR 0001: `1 + 1` in the source becomes `2`, so
  `(add ?a ?b)` no longer finds it and a search for `2` does. ADR 0002 records this.
- Removing the CLI and Python option is a breaking change to both interfaces.
- Tests that turned materialization on, or expected `1 + 1` and `2` to share a class
  because of it, need updating.

## Approaches

1. **New stage after `normalize` (chosen).** Keeps the semantic/syntactic split visible
   in the pipeline; each call site chains one extra function.
2. Last entry of `PASSES`. Gets the property tests for free and needs no call-site
   change, but blurs the split Juan wants to draw.
3. Keep folding in the analysis. Rejected: it is what this change removes.

## Left to the builder

- Name and location of the property-test reuse for the new stage.
- Whether the three call sites share a small helper instead of each chaining the call.
- Exact wording of ADR 0002.
