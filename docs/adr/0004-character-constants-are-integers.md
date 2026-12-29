# 0004. Character constants are lowered to integers

- Status: accepted
- Date: 2026-12-29

## Context

A character constant (`'a'`, `'\n'`, `'\x41'`) is an `Unsupported` expression today: `build_expression_kind` only
accepts integer and string constants. Three corpus specs in `eqClass08` use them (`print_example01`,
`print_example02`, `print_example03`), so they stop at an error instead of being searched.

Two representations were considered: a dedicated `ExprKind::Char` node, or lowering the constant to
`ExprKind::Int` with the value of its character.

## Decision

1. A character constant lowers to `ExprKind::Int(value)`. In C, `'a'` is a constant of type `int` whose value is the
   character's code, so the lowering is exact.
2. The decoding reuses `simple_escape` and `numeric_escape`, the same helpers `parse_string` uses.
3. Only a single, unprefixed, ASCII constant is accepted. `'ab'` (implementation-defined), `L'a'`/`u8'a'`
   (prefixed) and values above 0x7f stay `Unsupported`. Plain `char` is signed or unsigned depending on the
   platform, so `'\xff'` is `-1` or `255`, and declining is the only exact answer.
4. No new node is added to the CAst, the e-graph, the printer, the folder or the memory model.

## Why not a `Char` node

- **The CAst records meaning, not spelling.** `97`, `0x61`, `0141` and `0b1100001` already lower to the same
  `Int(97)` in `parse_integer`. `'a'` is one more spelling of that value. Since the matcher is semantic,
  `a == 'a'` and `a == 97` are the same program and should match without further work.
- **A `Char` node would have to be an integer almost everywhere.** Characters take part in arithmetic and
  comparisons (`c - '0'`, `c + 1`, `c >= 'a' && c <= 'z'`). Constant folding, comparisons and the memory model would
  each need an arm saying "a `Char` is an int here".
- **It would need an equivalence rule to match at all.** Without a rule turning `Char` into `Int`, `a == 'a'` would
  not match `a == 97`. The node would exist only to be rewritten into the integer it stands for.
- **It adds vocabulary to the e-graph.** The unary-operator decision (`Neg`/`Not`) already weighed e-graph size as the
  cost to watch under the thesis goal of containment.

## Consequences

- No node, printer, fold or memory-model change. The work is one match arm, `parse_char`, and tests.
- The printed form of a lowered constant is the number (`97`), not the character. Spans are taken from the source
  node, so a match still points at the original text; only a dump of the CAst loses the character form.
- Tests assert that `'a'` and `97` lower to the same node, which documents this decision in the code.
- A future need to treat text differently from numbers (a string-vs-number distinction in patterns) would mean
  adding `Char` then, and revisiting this ADR.
- Related: `docs/adr/0002-constants-are-folded-before-the-e-graph.md` (folding relies on constants being plain
  integers).
