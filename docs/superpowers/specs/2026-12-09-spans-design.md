# Spans: a match reports every location it occurs

Short design, 2026-12-09. Builds on `2026-12-08-search-first-pattern-design.md`.

## Intent

The point of csearch is to match expressions in code. A match must say where in the source it
happened. Juan's call: report **all** locations where the matched shape occurs.

## Goals

- Every `search_expr` result carries the source spans of the matched e-class.
- Every `search_statements` result carries, per non-`...` pattern element, the spans of the
  statement it matched (the matched statements only, not the enclosing body; Juan's call).
- Spans stay correct when classes merge: the analysis already unions span sets.

## Non-goals

- Telling apart two occurrences of one shape. Shape-equal code is one e-class (see
  `docs/notes/2026-12-09-shape-sharing-and-partial-order.md`), so a match is a shape plus all
  its locations.
- File identity: `Span` stays `{start, end}` byte offsets of one unit.
- `compile_pattern` (next step after this one).

## Approaches

1. **Spans in the e-class analysis (chosen, Juan's pick).** `load` fills the existing span set.
   `merge` already unions sets, so rewrites that merge classes keep every location.
2. Side index in `CodeBase`: goes stale on merge, leaves `merge` unused. Rejected.
3. Re-walk the `SpanTree` per match: exact but a full walk per match, duplicates approach 1.
   Rejected.

## Design

- **Load.** `CodeBase::load` stops dropping `LoweredUnit.spans`. It inserts `expr` bottom-up
  like the fork's `add_expr` (that method returns an `AppliedId` per node) but walks `expr` and
  the `SpanTree` together; after each insertion it adds that node's span to
  `analysis_data_mut(id).1`. `CAnalysis::make` keeps returning an empty set; `make` only sees the
  e-node, never the span tree, so it cannot fill it. Confirm the `SpanTree` and `RecExpr` have
  identical shape (`assert_same_shape` in `subset/lower/unit.rs` tests already pins it).
- **Types** (my call): `Match { subst: Subst, spans: Vec<Span> }` for expressions;
  `StatementMatch { matched: PoMatch, spans: Vec<Vec<Span>> }` for statements, one span list per
  non-`...` token, in token order. This replaces the earlier "no `Match` type of our own" rule.
- **Statement spans.** For token k, the class is `matched.node.elements[matched.assignment[k]]`;
  its span set is the answer. A pattern of only `...` has no elements, so `spans` is empty.
- **Order.** `SmallHashSet` iteration order is unspecified; spans are returned sorted by
  `(start, end)` so results are deterministic and testable.
- **Compat.** `search_expr` and `search_statements` change return types; their callers are the
  tests in `codebase.rs`, updated alongside.

## Constraints

- Docstrings say what, comments at most 2 lines, scratch files in `.tmp/`, `ast-grep` for code
  inspection (Juan's standing rules).
- A bad pattern is still `Err`, never a panic; a pattern with no match is `Ok(vec![])`.

## Tests to write (builder's list)

- `c = a + b;` reports one span covering exactly that expression's source text.
- Two statements of one shape (`c = a; d = b;`) give one plain match with two spans.
- The same assignment in two functions gives two spans on one match.
- A statement match reports the spans of the matched statements only, one list per element.
- `["..."]` alone matches with empty `spans`.
- A unit with nothing lowered is searchable and reports nothing.

## Left to the builder

Exact module placement of the insertion walk, and whether `Match` lives beside `CodeBase` or in
its own file.

## Open

- **Constant folding widens a match's spans (found in final review, 2026-12-09; resolved as intended
  behaviour, see the decision section below).**
  `CAnalysis::modify` unions `Add(1, 1)` with `Num(2)`, and `merge` unions their span sets. So on
  `x = 1 + 1; y = 2;` the pattern `(add ?a ?b)` reports the spans of `1 + 1` and of `2`. Class-level
  spans mean "every location of anything equal", not "every place this shape was written".

## Decision recorded for debate (Juan, 2026-12-09)

**Stands, not yet implemented: equivalences are user-chosen rewrite rules, never normalization
passes.** `(mul ?a 2)` to `(add ?a ?a)`, `x + 0 -> x` and the like are rules the user opts into:
they are domain specific, so stage 2 does not apply them. A pattern like `(mul ?a 2)` matches
`a + a` when the rule is enabled.

**Withdrawn: removing constant folding to narrow span reports.** Juan proposed it, then reversed
it the same day. A match is semantic: the e-graph reads `a + a` as `a * 2` through a rule, so the
pattern `(mul ?a 2)` matches that class. The span is syntactic: it reports the written text in the
matched class (`a + a`). So `(add ?a ?b)` reporting the literal `2` is the same behaviour as
`(mul ?a 2)` reporting `a + a`, and a `x + 0 -> x` rule making a bare `x` match `(add ?a ?b)` is
expected, not a defect. Class-level spans stay as built.

**Still open:**
- Whether folding stays always-on in `CAnalysis::modify` or becomes a user-enabled rule, for
  consistency with the point that stands. Spans are no longer a reason either way.
- Whether `CAnalysis` keeps `Option<i64>` as plain data.
- Provenance: reporting which rule connected a reported span to the pattern (the fork's
  `explanations` feature might help; not checked).
- **Ground versus schematic equivalence (Juan, 2026-12-09; input to the `compile_pattern` design).**
  Juan's remaining unease: `(add ?a ?b)` reporting the literal `2` feels wrong, while `(add 1 1)`
  matching `2` feels right. The split is the kind of equation that merged the classes. A
  *schematic* equation (`x * 2 = x + x`, `x + 0 = x`) holds for any operands and says something
  about the reported site itself. A *ground* equation (`1 + 1 = 2`, the only kind constant folding
  makes) holds for specific values, and in `x = 1 + 1; y = 2;` it reaches `y` only because a sum
  exists at another site. Proposed refinement, not decided: the e-graph keeps schematic rules only
  (no folding unions); `compile_pattern` evaluates a pattern's ground sub-expressions, so
  `(add 1 1)` asks for "a class whose constant value is 2", answered from `CAnalysis`'s
  `Option<i64>`. Generic patterns then get no value coincidences. Unchecked: whether the fork's
  `Pattern` can express a constant-value match (it may need a condition or an extension). This
  would revisit the "folding stays always-on" question above.
