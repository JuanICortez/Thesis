# Switch statements as an if/else chain (Rust source-rewrite step)

Status: **approved by Juan 2026-12-30, built.** Replaces the YAML-rules design of the same date (see "History"). Unblocks `print_example02`, whose only remaining error is `Unsupported Switch`.

## Intent

A `switch` over an identifier whose cases each end in `break` becomes an `if`/`else` chain (each later case in its own braced `else`), by a Rust pass in the source-rewrite stage. It runs on the C text, before TreeCParser parses it, and records every edit in the `SpanMap`. This is an **exception to ADR 0003** (syntactic normalization is rule-based); ADR 0005 records it.

## Why not YAML rules

A probe on 2026-12-30 (real C grammar, `ast-grep`) showed the rule route does not fit: `$$$B break;` and `$FIRST $$$REST` do not parse as patterns, and a rule cannot map over the list of cases (`expand.rs` splices captures verbatim). A rules-only decomposition exists (break to marker, peel any case, delete dead copies) but needs about nine rules and two extra phases. Juan chose the Rust pass.

## Design

A new module `source_rewrite/switch.rs`, run as its own step of `rewrite_source`: after the brace phase (so an unbraced `if (c) switch ...` is already braced) and before `continue_gets_step`. `expand.rs` and the translator are not touched.

**Eligible switch (all or nothing).** The switch is left alone unless every point holds:

1. The condition is an identifier `E`.
2. The body is a sequence of `case`/`default` labels and their statements; a `case` with an empty body followed by another label is *stacked* with it (they form one group).
3. Every label is `case V` with `V` a `number_literal`, a `char_literal` or an identifier (an enum constant), or `default`. Anything else (`case A+1:`, `case (1):`; `case -1:` is a `number_literal` in this grammar and is supported) makes the switch ineligible.
4. Every group except the last ends in `break;`. The last group may omit it.
5. A `default` is not stacked with `case` labels. It may sit anywhere.
6. No group body holds a `break` that targets this switch: none that is not inside a nested loop or `switch`. (Otherwise `if (c) break;` would become a `break` of whatever encloses the chain.) A `continue` is fine.
7. No preprocessor directive inside the body, and the switch does not touch a syntax error.
8. No group but the last declares a variable at its top level (a declaration is in scope for later groups in C, not once each group is a block), and no `case`/`default` label sits deeper than the switch body (Duff's device).
9. The switch has at least one `case` group (a lone `default` would become a bare block, which lowers to `Unsupported Compound`, so it is left alone).

**Result.** Each group becomes a branch, in source order, with the `default` group moved last as the final `else`:

- `case 1: case 2: B break;` becomes `if (E == 1 || E == 2) { B }`; each next group goes in its own braced `else { if (...) { B } ... }`; the `default` group becomes the innermost `else { B }`. The braced form, not `else if`, because the brace phase would rewrite `else if` into it on a second pass and the step must be idempotent.
- A switch without `default` has no final `else`.
- `B` is the group's statements without the trailing `break;`, copied verbatim as one text range.

Nested switches inside a body are copied as text and rewritten on the next round; the step repeats until no eligible switch is left. Rewrites run outermost first and never overlap.

**Why this is equivalent.** `E` is only read and only one group of a `break`-terminated switch runs, so the chain tests the same conditions. Constant labels of one switch are distinct (a C rule), so moving `default` last changes nothing: it runs exactly when no label matches. A body that assigns to `E` cannot affect a later test, because no later branch runs.

**Not handled, and what happens.** Fallthrough (a non-final group without `break`), `default` stacked with cases, non-constant labels, a switch on a non-identifier, an empty switch. The switch is left as it is, is reported as `Unsupported Switch`, and its function is skipped, as today. Nothing wrong is produced, because the whole shape is checked first.

**Spans.** `E`, each `V` and each body `B` are copies and map back exactly (one `CopySegment` each); `if`, `else`, `==`, `||` and the braces are synthesized and map to the whole original `switch`, as for the rules.

## Goals / non-goals

Goals: `print_example02` stops failing on `switch`; every eligible switch is rewritten; the step is idempotent and reaches a fixed point; spans stay correct.
Non-goals: fallthrough, a group ending in `continue`/`return`/`goto`, non-constant labels, switch on a non-identifier, modelling `switch` in the CAst, bare-block support in the lowering.

## Tests

- `switch.rs` unit tests, one behaviour each: a break-terminated switch with `default`; no `default`; last case without `break`; stacked labels (2 and 3); `default` in the middle moves last; char, enum and negative labels; a lone `default` is left alone; a `break` under an `if` makes it ineligible; a `break` inside a nested loop does not; a fallthrough, `case A+1:`, `case (1):`, `switch (i++)`, an empty switch, a `#if` in a body and a `default` stacked with a case are all left byte-identical; a nested switch is rewritten too.
- Add switch inputs to `golden_cases()`, so the existing contract tests cover them: idempotence, fixed point, and `rewrite_source_never_introduces_unsupported`.
- A span test: a copied body in a peeled group maps back to its original text; synthesized `if` maps to the whole switch.
- The existing `rule_tests.rs::a_continue_in_a_switch_inside_a_for_gets_the_step` must keep passing.
- The corpus run: record `print_example02`, and that the other specs did not change.
- `translate/tests/control_flow.rs:283` stays: it lowers without the rewrite, so `switch` is still `Unsupported` there.

## Left to the builder

Confirm the lowering accepts the `{ { B } }` a lone `default` inside an `else` can leave, and whether `print_example02` matches with `else { if ... }` against its `else if` pattern. If not, say so before adding a flattening step.

ADR 0005 records the exception: `docs/adr/0005-switch-is-rewritten-by-a-rust-pass.md`.

## History

The first version (2026-12-30, YAML rules: labels to conditions, merge, default last, peel) was approved, then found unbuildable as written by the probe above. A revised YAML decomposition was proposed and set aside by Juan in favour of this design.
