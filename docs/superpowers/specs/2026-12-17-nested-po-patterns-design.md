# Design: partial-order matching nested inside S-expression patterns (search side)

Written 2026-12-17. Status: **approved by Juan 2026-12-17 (including the 7b calls); nothing implemented.**
**Scope decision (Juan):** nested, slot-less bodies only; function-level bodies (`(fn ?f (body …))`) are
deferred ("I will need to match functions later on, for now only statements"). Open point 7.1 is therefore a
known limit of this stage, not a task. Claims are marked
**read** (seen in code, not run) or **proposed**. Decisions by Juan are marked as his.

## 1. Intent

Juan wants to search for a statement construct whose *compound body* matches a pattern, instead of
only a body with one fixed statement. Example: an `if` whose then-body contains an assignment to
`?x`, wherever in the body it is and whatever else surrounds it:

```
(if ?c (body ... (assign ?x ?y) ... ) ?e)
```

Today partial-order (PO) matching exists only at the top level (`search_statements` with a token
list, `PoSearcher`), so it cannot sit inside `if` or `while`. The goal is to make it a piece of the
ordinary pattern language, usable anywhere a `body` can appear, and sharing variables with the
patterns around it.

This supersedes the flat token-list `lhs` of `2026-12-15-po-splice-rules-design.md` (left side only;
that design's right-hand-side splice stays future work).

## 2. Goals, non-goals, anti-goals

**Goals**
- `...` is allowed anywhere among the children of a `(body …)` in an S-expression pattern passed to
  `search_expr` (Juan: "allow `...` anywhere inside a body").
- Variables are shared across the whole pattern, inside and outside bodies (`?x` in the condition and in
  the body must bind to the same class), and bodies may nest (an `if` inside a `while` body).
- Semantics inside a body are exactly those of today's top-level token lists: `...` matches any
  number of elements, the other tokens match distinct elements, the whole sequence must be some
  linear extension of the body's partial order, and with no `...` the tokens must cover the body.
- The change in the fork is additive and generic (no mention of C or of `body`), so it can be upstreamed.

**Non-goals (this stage)** (Juan: "search side only first")
- Using the new node on the right-hand side of a rewrite rule, splice tokens, named capture of skipped
  statements. A rule side containing the node is rejected with a clear error.
- The C-level pattern layer (`compile_*_pattern`, Python `if (?c) { ...; ?x = ?y; ... }`). **Wanted
  afterwards** (Juan); this design must not make it harder (section 6).
- Removing `search_statements` or `PoSearcher`. They stay; the top-level case is a special case
  of this design but is not rewritten here.

**Anti-goals**
- Changing what any existing pattern matches. Patterns with no `...` keep today's meaning.
- Cost blow-ups for existing searches (the new arm runs only for patterns that contain the node).

## 3. Constraints (read from the code)

- `Pattern<L>` has `ENode`, `PVar`, `Subst` (`slotted-egraphs/src/rewrite/pattern.rs`). A `(body a b)`
  pattern parses through `L::from_syntax` into a `Body` node plus child patterns, and `ematch_node`
  pairs `applied_id_occurrences` with the child patterns **by position**, so an existing body pattern
  means "exactly these children".
- The PO matcher already runs over a starting state and extends it: `po_match_all(pattern, elements,
  edges, init, key, elem_match)` with `ematch_from` and `state_key` (`rewrite/pomatch.rs`,
  `rewrite/ematch.rs`). A state is `State { partial_subst, partial_slotmap }`.
- The `Language` trait does not know about orders. Only `PoSearcher` is told how, via
  `get_po: fn(&L) -> Option<&PartialOrder>`. `define_language!` generates the `Language` impl, so a trait
  method cannot be overridden for `CSubset`; a function pointer is the working shape.
- `CSubset::Body` is `MultiBind<PartialOrder>` (slots + order). Only the function's body binds slots;
  nested bodies have `slots: []` (spec 2026-12-15, section 7, read from `subset/lower/stmt.rs`).
- The fork parser (`parse.rs`) reads `(op child…)`, parses each child as a pattern, and builds the node by
  calling `L::from_syntax` on the op with placeholder children. It has no notion of `...` inside a node.
- `Pattern` derives `Clone, Hash, PartialEq, Eq`; `PoToken` derives nothing yet.
- `csearch-core/src/codebase/pattern.rs::parse_pattern` guards the fork parser's panics (brackets,
  `:=`, unbalanced, empty) before calling `Pattern::parse`.

## 4. Approaches considered

| | Idea | Trade-off |
|---|---|---|
| **A (chosen by Juan)** | New `Pattern` variant holding the tokens, one new arm in `ematch_impl` | One pattern type; nesting, variables and slots compose by construction. Touches a widely used type: every `match` on `Pattern` needs an arm. |
| B | Split the pattern in csearch-core, search bodies separately, join with `MultiSearcher` | No fork change, but slot maps do not survive between searches (suspected from reading, untested), the join is a cartesian product, cost grows with nesting. |
| C (fallback, Juan) | Separate `PoPattern` tree type and matcher, additive | Nothing existing changes, easy to upstream; duplicates about 100 lines of `ematch_impl`/`ematch_node` that must be kept in step. |

Juan chose A and keeps C as the fallback if A proves too invasive (for example if the `Pattern`
change cascades badly).

## 5. Design (approach A)

**5.1 Pattern shape (proposed).** A new variant
`Pattern::Po { template: L, tokens: Vec<PoToken<Pattern<L>>>, get_po: fn(&L) -> Option<&PartialOrder> }`.
`template` is the node built the way the parser builds one today (op name, slots, placeholder
children for the non-`...` tokens), used to check the node kind and slots. `PoToken` gains
`Clone, Hash, PartialEq, Eq` (derived) so `Pattern`'s derives still hold. `Display` for the variant
prints `(body ... p ...)`, so patterns still round-trip.

**5.2 Parsing (proposed).** `...` is accepted as a child token only through a new entry point
(`Pattern::parse_po(text, get_po)`), so plain `Pattern::parse` behaves as today. When a node's children
contain `...`, build the variant; if `get_po(template)` is `None` the node is not an order and
the parse fails with an error naming the node ("`...` is only allowed inside an order node"). A node
with no `...` parses to `ENode` exactly as today (**Juan to confirm**, section 7).
csearch-core's `parse_pattern` keeps its guards and calls the new entry point with `body_order`.

**5.3 Matching (proposed).** In `ematch_impl`, an arm for the variant: for each e-node of the class with the
template's discriminant and `get_po(node) == Some(po)`, run `po_match_all(tokens, po.elements,
po.order, state, state_key, |p, e, s| ematch_impl(p, s.clone(), e.clone(), eg))`, and continue with each
resulting state. The node's own slots (the `MultiBind` binders) must go through the same compatibility
step `ematch_node` performs for an ordinary node. This is the main technical risk (section 7).
Variable consistency across the boundary is automatic because one `State` is threaded through.

**5.4 Everything else that matches on `Pattern`** gets an explicit arm: instantiation
(`pattern_subst`, `pattern_to_re`) and rule construction return a clear error or `unreachable` with a
message for the variant (search side only); `Searcher::vars` collects variables from the tokens.

**5.5 csearch-core.** `search_expr` is unchanged in signature; it parses with `parse_po` and so accepts
`...` inside `(body …)`. The rule compiler rejects a side whose pattern contains the variant. The CLI needs
no change (its pattern argument already goes through `search_expr`).

**5.6 Results.** `Match { subst, spans }` as today: the span is that of the root class (the whole `if`).
Per-token spans for statements inside a nested body are not reported in this stage.

## 6. The C layer afterwards (shape only, not built here)

`compile_*_pattern` currently rejects compound statements (decision recorded in memory,
"compile_pattern design"). Once this lands, the C layer can lower `{ ...; ?x = ?y; ... }` to
`(body ... (assign ?x ?y) ...)` and reuse the same node, with Python marking `...`. That decision gets
revisited when the C layer is designed; nothing here should block it. Why this matters now: the variant's
parser entry point and the `...` spelling are the same ones the C layer will emit.

## 7. Open points and risks

1. **Slots at a `Body` that binds.** The function-level body carries slots; a pattern such as
   `(fn ?f (body ... p ...))` has to keep the slot map consistent across the node. First task of the
   plan: a failing test over a function-level body, then the arm.
2. **`...`-less body patterns.** Proposed (my call): only a body *with* `...` becomes a PO node; `(body a b)`
   keeps its positional meaning, so no existing result changes. The cost is an inconsistency: `(body a)`
   and `(body ... a)` are different kinds of match. Revisit with the C layer.
3. **Multiplicity.** More `...` and more nesting mean more linear extensions per body, on top of the load
   cost already accepted (`from_source` roughly cubic per function). `po_match_all` memoises on (index,
   consumed, state key, assignment); nesting multiplies this per level.
4. **Hash-consing.** Identical bodies share one class, so a nested match is one match for all identical
   bodies (same rule as `search_statements`; spans list every location).
5. **`Pattern` change reach.** If adding the variant forces large edits outside `rewrite/`, stop and
   re-evaluate with approach C.

## 7b. Calls made after the builder check (mine, for Juan to confirm or change)

1. **Abandon trigger for approach A (my call).** The plan starts with a fork spike: variant + parser entry
   point + arm, one failing-then-passing test on a slot-less nested body. Checkpoint after the spike: if
   `cargo build` of the whole workspace needs edits to `Pattern` matches outside `slotted-egraphs/src/rewrite/`
   and `parse.rs`, or the spike needs a change to `po_match_all` or `ematch_node` (not just calls to them),
   stop and bring it to Juan before continuing; approach C is then on the table. Exhaustive-match arms
   inside `rewrite/` and `parse.rs` do not count.
2. **`get_po` is general (my call).** The variant applies to any node for which `get_po` returns `Some`.
   In `CSubset` that is `Body` and `Unit`; the fork API names neither. A class can hold several such nodes;
   the arm loops over them as `PoSearcher` does.
3. **`...` placements (my call).** `(body ...)` is valid (matches an empty or any body, since `...` takes
   any number of elements); adjacent `...` are valid and equal to one; `...` is only accepted as a child of
   a node (a bare `...` pattern is a parse error, so `search_expr("...")` fails with the usual pattern error).
4. **Round trip (my call).** Not required: `Display` prints the variant for debugging only, and no feature
   needs to re-parse it. `Hash`/`Eq` on the variant compare `get_po` as a function pointer, or the builder
   may exclude it from both; either is acceptable.
5. **Performance (my call).** No numeric target. Acceptance tests use small sources (a few statements per
   body). Memoisation comes from `po_match_all` as is; no extra state-key work unless a test shows a problem.

## 8. Acceptance tests (proposed)

All through `search_expr` on small C sources.
1. `(if ?c (body ... (assign ?x ?y) ...) ?e)` matches an `if` whose then-body has other statements
   around the assignment, and does not match when no assignment is there.
2. `?x` shared between the condition and a nested assignment: matches `if (a > 0) { a = 1; }`, not
   `if (a > 0) { b = 1; }`.
3. Nesting: an `if` in a `while` body, each with `...`, matches; an `...` in only the inner body
   matches.
4. The same body in two functions is one match; the root span reports both locations.
5. A node that is not an order with `...` (`(add ... 1)`) fails to parse with a clear error.
6. A pattern with a bad `...` inside a rule side is rejected by the rule compiler.
7. Existing tests (`expr_search`, `stmt_search`, rules) pass unchanged; patterns with no `...` match as before.
8. Fork-level: the new arm matches across states with bound variables outside the node (a variable bound
   before the node constrains tokens inside it).
