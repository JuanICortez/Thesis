# Design: statement-list rules with splicing (token-list rules in JSON)

Written 2026-12-15. Status: **design only, nothing implemented.** Claims are marked
**verified** (run in this repo), **read** (seen in code, not run) or **proposed**.

## 1. Motivation

Target rewrite (from Juan):

```c
if (x + y > 20) { return 1; } else { return 0; }
```
becomes
```c
if (x + y > 20) { return 1; }
return 0;
```

The else branch moves out of the `if` and its statements become siblings of the `if` in the
enclosing body.

## 2. What the current rules can and cannot do

- **Verified.** A fixed-shape rule works, in the whole-body case and with statements before or
  after the `if`:
  `lhs: (if ?c (body (return ?a)) (body (return ?b)))`
  `rhs: (body (if ?c (body (return ?a)) (body)) (return ?b))`.
  The flat query "`if` without else, then `return ?b`" matches 0 times before saturation and 1
  time after.
- **Verified.** Generalising the else (`?e` in place of `(body (return ?b))`) fires but yields a
  *nested* block: `(body (if …) (body …))`. A flat query matches 0 times on single-return,
  multi-statement and else-if inputs; a query for the nested form matches 1 time. `?e` binds to
  the else `body` node and the rhs inserts it as one element.
- **Read.** The rule layer (`rewrite/compile.rs`) only builds plain `Pattern` rules. The fork's
  `po_rewrite` (`rewrite/po_rewrite.rs`) is not reachable from `RuleSpec`/JSON; only the search
  side (`codebase/search.rs`, `codebase/pattern.rs`) uses `PoSearcher`.
- **Read.** `po_rewrite` replaces matched elements in place, one for one, and asserts that
  `lhs` and `rhs` have `...` at the same positions. It cannot make a body longer.
- **Read.** `PoSearcher`'s `...` already matches the elements it does not pick (`assignment`
  records only the non-`...` tokens); they are just not exposed to the applier.
- **Not checked.** `examples/rules.json` ends with an unfinished `{"name": ""}` entry. Whether
  that file parses was not run.

The only conditions are `const` and `nonzero` (`rewrite/conditions.rs`). Nothing says "this
branch terminates", so no sound rule covers an arbitrary then-branch; the then-branch stays
pinned to `(return ?a)`.

## 3. Decision taken

**Rules in the JSON take token lists**, the same shape as `--stmts` on the CLI: each token is
`...` or a pattern string. Rules over a body's statements then become expressible in the rule
file without a built-in.

Decided by Juan, 2026-12-15.

## 4. Proposed design (Level 1: splice on the rhs only)

Not yet confirmed by Juan except where marked in section 6.

- **JSON.** `lhs` and `rhs` are each either a string (today's plain rule) or an array of
  tokens. Both sides of one rule must be the same kind. Example:
  ```json
  {"name": "drop-else",
   "lhs": ["...", "(if ?c (body (return ?a)) ?e)", "..."],
   "rhs": ["...", "(if ?c (body (return ?a)) (body))", "?e*", "..."]}
  ```
  Token `?e*` means "the statements of the body bound to `?e`, in order" (zero statements
  splice nothing). Spelling decided by Juan, 2026-12-15: regex-like "zero or more", and `...` is
  its anonymous form. A token is a splice only when it is exactly `?name*`; a `*` inside a larger
  pattern stays ordinary text. Tokens are classified by string match in `codebase/pattern.rs`
  and `rewrite/po_rewrite.rs` (**read**), so this is one more arm in each. Quote `?e*` on the
  CLI (`--stmts`) so the shell does not glob it; JSON is unaffected.
- **Left side.** Unchanged `PoSearcher`: `...` for skipped statements, patterns for the rest.
- **Right side.** A new token kind `Splice(name)` beside `Elem` and `Ellipsis`. At apply time it
  reads the `Body` node of the class bound to `name` and inserts its elements where the token
  stands. One token can therefore produce several elements.
- **Edges.** *Superseded, see section 10.* (Original text: recompute with the existing `EdgeFn`.
  No such function exists over e-graph elements.)
- **Fork changes** (to upstream): a `PoToken::Splice` variant, `PoApplier::apply` letting one
  token expand to several elements, and relaxing the "same `...` positions" assertion in
  `po_rewrite`. Fork-side tests next to `tests/po_match/`.
- **Compile-time checks** in `compile_rule`: both sides the same kind; every `?name*` is bound
  on the lhs; a spliced name binds a body class (checked at apply time, a non-body binding
  skips the match); the existing slot and unbound-variable checks extend to token lists.

## 5. Deferred (Level 2: named capture on the lhs)

`?rest*` on the left (same spelling as the Level 1 splice), binding the skipped statements, or the whole contents of a nested
`body` pattern. More general (can move or reorder runs) but:

- `Subst` maps names to one `AppliedId`, not a set of elements. The likely answer is to bind a
  capture to a fresh `Body` class holding the captured elements and their induced order, so a
  splice is "expand that class".
- A capture inside a nested `body` needs a pattern node that holds a token list, which touches
  `Pattern` parsing and e-matching in the fork.

Start with Level 1; revisit if a real rule needs to move statements it did not match.

## 6. Open decisions (recommendations, not yet confirmed)

| Question | Recommendation |
|---|---|
| Splice blocks that declare variables? | **Revised 2026-12-15 after reading `MultiBind` and lowering: no declaration check is needed.** Only the function's `Body` binds slots; nested bodies always have `slots: []` (**read**, `subset/lower/stmt.rs`). Keep one defensive guard: skip the match if the spliced `Body` has non-empty `slots` (cannot come from lowering). |
| Edges: recompute or remap old ones? | **Remap the old order conservatively** (section 10). Recomputing is not available: nothing computes edges from e-graph elements. |
| Flatten as a named built-in as well? | **No** for now; a token-list rule covers it. |
| Spelling of the splice token | **Decided (Juan, 2026-12-15): `?e*`.** Renaming variables to `*e` was rejected as too large (touches `Pattern` parsing and the e-matcher). |

## 7. Risks

- **Scoping (largely a non-issue, revised).** `MultiBind` is `{ slots: Vec<Slot>, elem }` with
  public fields (**read**, fork `lang.rs`). Lowering gives every name one function-wide slot
  (`Names`, `subset/lower/build.rs`) and only the function body binds them; nested bodies have
  `slots: []`. So splicing a nested block moves no binders and cannot capture or shadow
  anything the model distinguishes. The cost is a pre-existing approximation, not a splice
  problem: same-named variables in different C scopes already share one slot, so C shadowing
  is not modelled.
- **Match multiplicity.** `...` matches across every valid ordering, so one rule can produce
  several matches per body and more elements mean more linear extensions. This adds to the
  accepted load-time cost (`from_source` is roughly cubic in statements per function).
- **Soundness stays with the rule author.** The splice is meaning-preserving only because the
  lhs pins the then-branch to `return`. A rule that spliced out of a non-terminating branch
  would be unsound; the engine does not check this.

## 8. Acceptance tests (from the experiments above)

All against the C samples used on 2026-12-15 (single-return else, statement before, statement
after, multi-statement else, else-if chain):

1. Flat query "`if` without else, then the else's statements as siblings" matches 0 times
   before saturation and 1 time after, for each of the five inputs.
2. The original if/else form still matches after saturation (rules add equivalences).
3. A then-branch that does not end in `return` is not rewritten.
4. An else body that declares a variable is spliced, and the function body's slots are unchanged.
5. Fork-level test: a splice token expands to the right elements and edges.

## 9. Non-goals

- A `terminates` condition (would make the then-branch general).
- Variadic variables in plain `Pattern` syntax.
- Changing stage 2: equivalences stay user-chosen rules.

## 10. Revisions found while planning (2026-12-15)

Read while writing `docs/superpowers/plans/2026-12-15-po-splice-rules.md`. **Not yet confirmed by Juan.**

1. **There is no `EdgeFn` to reuse (read).** `subset/deps.rs` computes dependencies on the CAst
   (`dependencies_of(&Function)`) before lowering; `CAnalysis` stores no reads or writes; the
   fork's `EdgeFn` hook has no implementation in `csearch-core`. Replacement: the applier builds the
   new order by **remapping the matched body's order**. Untouched elements keep their edges. A
   replaced segment's run inherits every edge of the elements it replaces, and the run is the
   sequential composition of its tokens (a splice contributes its body's own order). This only
   ever adds constraints, so it cannot be unsound; the cost is that some reorderings are missed.
   A match whose remap would be cyclic is skipped.
2. **A separate applier, not a change to `po_rewrite` (read).** `PoToken` is also the matcher's
   token type, so a `Splice` variant would be matchable on the lhs. Instead: a new
   `SpliceToken` (rhs only) and a new `PoSpliceApplier` in a new fork file, leaving `PoApplier`,
   `po_rewrite` and their tests untouched. Segments between `...` tokens pair up lhs to rhs.
3. **Tags already exist (read).** `rewrite/tags.rs` maps a side's tag to a Searcher/Applier kind
   (only `pat` today). Token-list rules become tag `po` on both sides; an array side implies it.
   Existing test `an_unknown_tag_lists_the_known_ones` must expect `known: ["pat", "po"]`.
