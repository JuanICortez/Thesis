# Design: `compile_pattern` (roadmap item 3, steps A and B)

> **Superseded 2026-12-12 (Juan):** `search_constant` and `CompiledPattern.constant` were removed; patterns match by structure only and a user wanting `2` to find `1 + 1` turns materialization on. Sections below that mention them describe the removed design. See ADR 0001.


_2026-12-12. Follows `2026-12-10-roadmap-design.md` (item 3) and
`docs/adr/0001-constants-are-known-not-materialized.md`. Step C (whole functions,
wildcard function or callee names) is a later plan._

## Intent

Users will write patterns in C with wildcards (`_ + 2`, `?a = _; ...; return ?a;`).
Python owns that surface syntax (the Python front end and the DSL come later, items 4
and 5). Rust must turn a *valid C fragment* into the S-expression patterns that
`search_expr` and `search_statements` already accept, running the same translation and
normalization as real code so that `x += 1` finds `x = x + 1`.

The goal is a Rust surface that is small and generic: Rust knows `CSubset`, and knows
nothing about wildcards, `_`, `?a` or `...`. Python knows the surface syntax and the
printed form of the S-expressions it substitutes into, never the wrapper or the
structure around the fragment.

## Goals, non-goals, anti-goals

Goals:
- Compile one C expression and one C statement sequence to patterns.
- Evaluate a fully ground expression to its constant, so ADR 0001's value matching works.
- Add the search entry point for value matching.

Non-goals (this design):
- Whole-function patterns and wildcard function or callee names (step C, needs fork work).
- `...` nested inside compound statements: `search_statements` matches only the top-level
  statement order of one body.
- Ground sub-terms inside a larger pattern (`(mul (add 1 1) ?x)`), per ADR 0001.
- Types: a pattern ignores declared types, like the rest of the pipeline.

Anti-goals: Rust parsing `_`, `?x` or `...`; Python knowing `unit`, `fn`, `body`,
`return` or the order edges printed inside a body.

## Constraints

- Lowering gives each identifier a fresh slot (`$f0`, `$f1`), so the identifier that
  produced a slot is lost in the output. `Names` (`subset/lower/build.rs`) already maps
  name to slot per function; the compiled result must carry that mapping.
- The printed body also lists order edges (`... 0 < 2 1 < 2`), and the edges depend on
  which statements are present. `search_statements` recomputes order from its tokens, so
  Rust must return only the statements.
- Normalization can change the statement count of a fragment (`for_to_while`,
  `hoist_declarations`), so Python cannot remember an `...` as a source position.
- Probed 2026-12-12: undeclared identifiers lower as slots bound by the body, and a bare
  call statement `__ellipsis();` lowers to the body element `(call __ellipsis)`.

## Approaches

1. **Python wraps and unwraps** the fragment and reads the lowered `unit/fn/body` text.
   Rejected: Python would depend on `CSubset`'s layers, which have already changed once
   (the body encoding, 2026-12-05).
2. **Rust receives wildcard lists and prints `?name` itself** (the roadmap's original
   `compile_pattern(c_source, wildcards, named)`). Rejected by the author: it works, but
   Rust would learn the idea of a pattern variable list; the author prefers Python to do
   the slot substitution.
3. **Rust wraps, lowers and unwraps; Python substitutes slots and marks `...`** (chosen,
   author's choice 2026-12-12). Rust stays free of surface syntax; Python knows only the
   `(var $slot)` form and the marker statement it chose itself.

For `...`, a remembered source position was considered and rejected (see Constraints);
Python keeps the ellipsis as a **marker statement** instead, which Rust lowers like any
call.

## Design

### Rust surface

```rust
pub struct CompiledPattern {
    /// Expression: exactly one entry. Statements: one entry per top-level statement.
    pub items: Vec<String>,
    /// Pairs of (printed slot, source identifier), for every identifier the fragment used.
    pub binders: Vec<(String, String)>,
    /// Expression only: the value of the fragment when every leaf is a literal.
    pub constant: Option<i64>,
}

pub fn compile_expr_pattern(fragment: &str) -> Result<CompiledPattern, PatternError>;
pub fn compile_stmts_pattern(fragment: &str) -> Result<CompiledPattern, PatternError>;
```

Final names and the home module are the builder's choice (`pattern.rs` already holds
the S-expression pattern code).

`compile_expr_pattern`: wraps the fragment as `int __pat() { return <fragment>; }`, runs
`build_translation_unit`, `normalize` and `lower_translation_unit`, then takes the single
returned expression out of the lowered function. `compile_stmts_pattern`: wraps it as
`void __pat() { <fragment> }` and returns the body's elements, in order, without order
edges. Both fail with `PatternError` when the fragment does not parse, a function is
skipped by lowering (carry the reason), or the result is not the expected shape
(for example an expression fragment that lowers to no return value).

`binders` come from the function's `Names` table, exposed through `LoweredUnit` (or an
equivalent minimal addition). Slots are printed exactly as they appear in `items`.

`constant`: for an expression, evaluate it with the same semantics as `CAnalysis`
(checked `i64` arithmetic, division by zero is `None`) by adding it to a scratch e-graph
and reading the analysis value, so Python never reimplements arithmetic. It is `Some`
only when the expression has no variables.

### Value search

```rust
impl CodeBase {
    pub fn search_constant(&self, value: i64) -> Result<Vec<Match>, SearchError>;
}
```

Returns one `Match` (empty `subst`) per e-class whose analysis constant equals `value`,
with that class's spans. It is independent of the materialization flag. It scans
`EGraph::ids()`.

### Python's side (specified here, built in items 4 and 5)

- Turn `_` into a fresh reserved identifier each, `?a` into one identifier per name, `...`
  into the statement `__ellipsis();`. Keep the identifier list and the marker name.
- Call the matching compile function. For each item, replace `(var <slot>)` by `?<name>`
  using `binders`. In a statement list, replace an item equal to `(call __ellipsis)` by the
  token `...`, collapsing adjacent ones.
- If `constant` is `Some` and there are no wildcards, call `search_constant`; otherwise
  `search_expr` or `search_statements`.

### Worked example

`?a = _; ...; return ?a;` becomes the fragment `__a = __w0; __ellipsis(); return __a;`.
`compile_stmts_pattern` returns items
`["(assign (var $f0) (var $f1))", "(call __ellipsis)", "(return (var $f0))"]` and binders
`[("$f0","__a"), ("$f1","__w0")]` (slot numbers vary). Python produces the tokens
`["(assign ?a ?w0)", "...", "(return ?a)"]` for `search_statements`.

## Tests (from the author's requirements)

- An expression fragment returns a single item with the right shape (`__w0 + __w1`
  gives an `add` of two distinct slots; `__w0 + __w0` gives the same slot twice).
- Normalization applies: `__w0 += 1` compiles to the same item as `__w0 = __w0 + 1`.
- Binders list each identifier once, mapped to the slot printed in the items.
- A statement fragment returns its statements in order, the marker included, without order edges.
- `constant`: `1 + 1` is `Some(2)`, `(1 + 1) * 3` is `Some(6)`, `1 / 0` is `None`, a
  fragment with an identifier is `None`.
- Invalid C and an unlowerable fragment return `PatternError`, never a panic.
- `search_constant(2)` returns the spans of both `2` and `1 + 1` with materialization off
  and on; `search_constant` on a value nobody computes returns nothing.
- End to end on C source (Rust side, simulating Python's substitution in the test):
  `x += 1` pattern matches code `x = x + 1`; distinct wildcards do not unify.

## Settled after the builder check (2026-12-12)

- **Ground expressions stay structural.** Stage 2 has no folding pass, so `1 + 1` compiles to
  `(add 1 1)`, not `2`. Python picks `search_constant` or `search_expr` from `constant`.
- **Slot printing.** A sub-term prints its slots the same way the whole unit does
  (`(var $f0)`). The builder checks that `binders` uses the same text; Python substitutes before
  anything reaches `parse_pattern`.
- **One slot per identifier.** `Names` is flat per function, so shadowing cannot give a name two
  slots. Adding a field to `LoweredUnit` (or a single-function entry point) is acceptable.
- **Item count follows the normalized form** (builder's call, mine): `int x = 1;` is one
  assignment. Tests use flat statements.
- **Shape guard** (my call): a fragment is rejected unless the wrapped source lowers to exactly
  one function (`seen == 1`, nothing skipped). This catches `}` injection and a fragment that
  defines `__pat`. Python chooses reserved names that cannot collide.
- **`search_constant`** (my call) respects `ensure_usable`, and returns every class whose constant
  is `value`, with `spans_of` for each, like `search_expr` (classes without spans included).
- **Literals** that overflow `i64` or are not integers already fail in lowering; `compile_*` returns
  that as a `PatternError`, and a test pins it.
- **Compound statements are rejected** (author's decision, 2026-12-12): a statement fragment
  containing `if`, `while`, `for`, `do`-`while` or a nested block makes `compile_stmts_pattern`
  return a `PatternError` naming the construct, so a pattern never silently matches nothing.
  Relax it once nested statement tokens are verified. Add a test per construct.

## What is left to the builder

Names and module placement; the exact shape of `PatternError`; how `LoweredUnit`
exposes the binder names; how to pull the single expression or the body elements out of
the lowered tree.

## Done when

Both compile functions and `search_constant` exist with the tests above passing, and the
roadmap document's item 3 section points here for steps A and B.
