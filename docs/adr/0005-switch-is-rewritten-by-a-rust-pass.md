# 0005. `switch` is rewritten by a Rust pass (an exception to ADR 0003)

- Status: accepted
- Date: 2026-12-30
- Design: `docs/superpowers/specs/2026-12-30-switch-peeling-design.md`
- Plan: `docs/superpowers/plans/2026-12-30-switch-peeling.md`

## Context

`switch` lowers to `Unsupported`, and the function that holds it is skipped. `print_example02` stops on it. The
tree-sitter C grammar gives every `case` its own `case_statement`, as siblings in the switch body, and a stacked
label (`case 1: case 2:`) is an empty statement followed by one with a body.

ADR 0003 says syntactic normalization is rule-based, and its consequences say "there is no Rust fallback". The first
design followed it: YAML rules that turn labels into conditions, merge stacked labels, move `default` last and peel
one case at a time. It was approved, then probed on 2026-12-30 against the real grammar, and it could not be built as
written.

## Decision

1. `switch` is rewritten by one Rust step, `source_rewrite/switch.rs`. It runs on the C text, after the brace phase
   and before `continue_gets_step`, with the same round loop as the rule phases, and records every edit in the
   `SpanMap`. `expand.rs` and the translator are unchanged.
2. A switch is rewritten only when the whole of it is supported: the condition is an identifier; every label is a
   constant (number, character or enum identifier) or `default`; every group but the last ends in `break;`; no
   `break` in a body targets the switch; no preprocessor directive in it; no top-level declaration in a group other than the last; no label nested inside a body. Stacked labels join with `||`, and `default`
   becomes the last `else`. Anything else is left as it is and stays `Unsupported Switch`.
3. The chain is written `if (..) { B } else { if (..) { B } else { .. } }`, not `else if`. The brace phase runs first
   and rewrites an `else if` into this form on a second pass, so `else if` would make the step not idempotent.
4. A lone `default` is left alone: its result, a bare block, lowers to `Unsupported Compound`.

## Why this is an exception to ADR 0003

ADR 0003 puts syntactic transformations in YAML rules so that adding one is a rule and a golden case, and so that
there is one mechanism with one span-mapping path. `switch` does not fit that mechanism, for reasons found by the probe:

- **The patterns cannot be written.** `$$$B break;` parses as a declaration of a variable named `break`, because the
  placeholder is an identifier; `$FIRST $$$REST` (two adjacent placeholders) does not parse either. So no rule can
  say "a case body without its trailing `break`" or "everything after the first case".
- **A rule cannot map over a list.** `expand.rs` splices a `$$$` capture verbatim, so no single rule turns N cases
  into N-1 `else`s.
- **The rules-only decomposition is costly.** A route exists (replace a case-ending `break` by a marker comment, peel
  any case, leave a dead copy of it in the `else` switch and delete it with a guarded rule, merge stacked labels with
  two local rules). It needs about nine rules and two extra phases, copies the remaining cases at every peel, and
  leaves markers in the text of a switch that stays unsupported. A Rust pass over the tree is shorter and easier to
  check than that.

What keeps the exception narrow: it is one pass for one construct; it still works on the C text before TreeCParser
parses it, so the CAst, the translator and the search side are untouched; it still records each edit as copy segments
and synthesized text in the `SpanMap`, so spans map back as for the rules; and ADR 0003 stays in force for every other
rewrite. A later construct that needs the same escape hatch needs its own justification.

## Consequences

- There are now two mechanisms in the source-rewrite stage: YAML rules and the switch pass. A change to the round
  loop (`run_rounds`) touches both.
- The result for a supported switch is exact and tested (golden cases, idempotence, fixed point, spans). An
  unsupported one is untouched.
- Not handled: fallthrough, a group ending in `continue`, `return` or `goto` instead of `break` (not last), `default`
  stacked with cases, non-constant labels, a switch on a non-identifier, an empty switch, a lone `default`.
- `E` is read once per label (`a == 1 || a == 2`), not once, so a `volatile` `E` would be read more often than in the original.
- `else { if .. }` replaces `else if`. The lowering already treats both the same (`Else` over an `If`).
