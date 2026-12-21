# Translation-unit lowering: design

Approved 2026-12-08 (Juan). Short design for a small change.

## Intent

Stage-3 lowering turns one function into an `Fn` node over a `Body`
(`subset/lower/`, `lower_function`). This adds the level above it: one node for a
whole translation unit, so a search can match across the functions of a file.

## Decisions (Juan's)

- **The unit is a discrete order.** A `PartialOrder` over the lowered `Fn` nodes
  with no edges. Source order between functions does not matter to a search.
  Pinned in the fork by `po_search_with_no_edges_ignores_element_order` and
  `po_search_with_no_edges_matches_any_subset_through_an_ellipsis`
  (`crates/slotted-egraphs/tests/po_match/searcher.rs`): with no edges every
  permutation matches, and a subset needs a `...` because a pattern must account
  for every element.
- **One translation unit per e-graph.** No cross-unit sharing to plan for; the
  `Fn` nodes still hash-cons within the unit.
- **Skip and report.** A function that fails to lower is left out and listed,
  not allowed to fail the unit. The index then covers most of a file, and the
  caller can see what is missing, so a miss never reads as a clean "no match".

## Design

- **Node:** `Unit(PartialOrder) = "unit"` in `CSubset`. One element per lowered
  `Fn`, in source order, no edges.
- **Entry point:** `lower_translation_unit(&TranslationUnit) -> LoweredUnit`:
  the `RecExpr<CSubset>`, its `SpanTree` (root span is the unit's), and
  `skipped: Vec<Skipped>`.
- **`Skipped`:** the function's name where there is one, plus an
  `UnsupportedError { kind, span }`. A function that fails `lower_function` is
  skipped whole. Stage 1's `ItemKind::Unsupported` items (globals, typedefs) are
  listed too, so nothing is dropped silently.
- **Counts:** `LoweredUnit` carries the number of functions lowered and seen, so
  the "we fully lower N% of functions" evaluation figure is read straight off it.
- **Empty unit:** a unit where nothing lowers is still a valid `Unit` with no
  elements.

## Approaches

1. **`Unit(PartialOrder)` with no edges (chosen).** Keeps the `...` subset
   matching, and the shape matches `Body`, so one searcher serves both.
2. **`Unit(Vec<AppliedId>)`.** Simpler, but gives up subset matching and the
   order-insensitive match.
3. **Fail the whole unit on one error.** Rejected: real firmware code would
   refuse most files.

## Non-goals

- Call edges between functions, or any ordering between them.
- Cross-unit sharing.
- Fixing the parameter-versus-local collision (flat binding).

## My calls, for Juan to check

`Unit`, `LoweredUnit` and `Skipped` are names I chose. `Skipped` carries a name
only for functions; an unsupported item has none.

## Left to the builder

Where `lower_translation_unit` lives (`subset/lower/` or a sibling file), and the
exact shape of the counts.
