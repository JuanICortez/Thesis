# 0001. Constants are always known, but not materialized in the e-graph by default

- Status: accepted
- Date: 2026-12-12
- Roadmap item: 2 (analysis flag), see `docs/superpowers/specs/2026-12-10-roadmap-design.md`

## Context

`CAnalysis` computes, for every e-class, an `Option<i64>` constant (literals plus
`add`, `sub`, `mul`, `div` over known constants) and the set of source spans of the
nodes in the class. Until now `CAnalysis::modify` also *materialized* each known
constant: it added a `Num(n)` node and unioned it with the class, so `1 + 1` and `2`
ended up in one e-class.

Spans are stored per e-class, so a union merges the span sets. Materializing therefore
changes what a search returns:

- Searching `(add ?a ?b)` should return the spans of the sums written in the code. With
  `1 + 1` and `2` both present, the class holds an `add` node, so the match also
  returns the span of the literal `2`, which is not a sum but only the value of one.
- Searching `2` should return both `2` and `1 + 1`, because both evaluate to 2.

Materializing delivers the second behaviour at the price of the first, and it also adds
one `Num` node per intermediate sum to the graph.

The roadmap design first described the flag as `make` returning `None` for the constant
when folding is off. That also hides literals, which breaks the rule conditions `const`
and `nonzero` (`rewrite/conditions.rs`): they read the same `Option<i64>`, so
`:when (nonzero ?x)` could never hold, not even for a plain `5`.

## Decision

1. The constant value stays in the analysis data **always**: `make` and `merge` do not
   depend on any flag. Rule conditions and the unsound-rule assertion in `merge` keep
   working.
2. The flag controls only **materialization**. `CAnalysis { materialize_constants: bool }`;
   when `false`, `modify` neither adds `Num(n)` nor unions anything. The default is
   `false`. The CLI exposes it as an opt-in (the roadmap's `--no-const-fold` becomes
   the default behaviour; the opt-in flag name is chosen in the plan).
3. Patterns are split by whether they contain variables:
   - **Structural** (contain `?x` or wildcards, such as `(add ?a ?b)`) match by node
     structure, so only classes that really contain that node match.
   - **Ground** (no variables, such as `2` or `(add 1 1)`) are evaluated and match **by
     value**: every class whose analysis constant equals the result matches, so `2` and
     `(add 1 1)` both return the spans of `2` and of `1 + 1`.
4. Value matching is implemented in item 3 (`compile_pattern`), not here. In its first
   version it applies to a **whole** ground pattern only. Ground sub-terms inside a
   larger pattern, such as `(mul (add 1 1) ?x)`, are not value-matched: the fork's
   `Pattern` cannot express "any class with constant c", so that needs fork work and is
   deferred.

## Consequences

- `(add ?a ?b)` returns only written sums; `2` and `(add 1 1)` return both the literal
  and the sum. These two behaviours no longer pull against each other.
- Until item 3 lands, with the default setting a search for the literal `2` returns only
  `2`, not `1 + 1`. This is accepted as a temporary gap.
- Tests that expect `1 + 1` and `2` to share a class must turn materialization on.
- A rewrite rule cannot replace materialization: a `PatternApplier` cannot compute
  `a + b`, and a custom applier that did would union `Num` into the class and bring the
  span pollution back. Rules that equate expressions (`x * 2` => `x + x`) still merge
  span sets by design; that is a property of equivalences, not of constants.
- Because values remain known, `merge` still asserts that two classes never equate
  different constants, so an unsound rule is still caught.

## Alternatives considered

- **Flag hides the constant entirely** (the roadmap's first wording): rejected because
  it disables the `const` and `nonzero` conditions.
- **Keep materializing and filter spans by the node kind that produced them**:
  rejected because it would also drop the spans that rule-derived equivalences are
  meant to return.
- **Materialize by default**: rejected; it is the behaviour this decision removes, kept
  only as an opt-in.
