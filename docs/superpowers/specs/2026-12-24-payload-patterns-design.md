# Callee and string payloads in patterns (G2)

Status: **proposed, awaiting Juan's approval.** Roadmap item G2 of `2026-12-23-corpus-gaps-roadmap.md`.

## Intent

A pattern can name a callee and hold a string: `printf("Inside\n")`, `f(?x)`. Today both fail at search time with
`FromSyntaxFailed`. They block 5 corpus specs and the callee half of `eqClass06`, and real code is full of calls.

## What is wrong today

The language already accepts them: `Symbol` is a `bare_language_child!` and builds from a single string element, so
`Call(Symbol, ..)`, `Str(Symbol)` and `Fn(Symbol, ..)` need nothing. The gap is the fork parser
(`crates/slotted-egraphs/src/parse.rs`): `parse_nested_syntax_elem` sends every child that is not a slot through
`parse_pattern`, where a bare `printf` is read as a whole node and rejected. The tokenizer also splits on whitespace
and `()[]`, so a decoded string such as `Inside\n` cannot be one token, and `Display` prints payloads raw, so a
lowered pattern does not survive being printed and parsed again.

## Approaches

1. **Double quotes with C escapes (chosen by Juan).** A quoted token is always a payload; bare identifiers stay as
   they are; `Display` quotes a payload only when it must.
2. Raw strings (`#"..."#`): no escaping, but newline and NUL are awkward. Rejected.
3. Quote every payload: unambiguous, but numbers and names are quoted too and every expected string changes. Rejected.

## Design

- **Tokenizer:** `"` starts a quoted token read to the closing `"`. Escapes: `\n \t \r \" \\ \xNN` (`\x00` is NUL).
  Any other escape, a raw newline-free unterminated string, or a stray `"` inside a bare token is a `ParseError`.
- **Parser:** a quoted token as a child is a payload (`NestedSyntaxElem::String`), never a node. A bare identifier
  child is tried as a node first (existing behaviour); if it is not one, it is a payload.
- **Display:** a payload string is printed quoted, with escapes, iff it is empty, contains whitespace, `()[]`, `"`,
  `\` or a control character, starts with `?`, `$`, or `:=`, or is `...`. Everything else prints bare, so existing
  expected strings do not change.
- **Round trip:** `parse(display(p)) == p` for every pattern; this is the property that makes the C-pattern path
  (lower, print, parse) correct.
- **Where it lives:** the fork (`parse.rs`, `Display`), upstreamable, on a fork branch; the outer repo moves its
  submodule pointer. `csearch-core` and the Python side need no change beyond tests.

**My call, flagged:** a callee named `return_void` is also a nullary node. The parser retries once, reading every bare
identifier child as a payload, when the first attempt cannot build the parent. It is one small function; drop it if
you would rather accept that limit.

## Goals / non-goals

Goals: calls with a fixed callee and string constants match, in expression and statement patterns, and round-trip.
Non-goals: a wildcard callee (`?f(x)`): the callee is a payload, not a child e-class; char constants (G4); any
corpus-shaped special case.

## Tests

Fork: tokenizer escapes and errors, payload child, node-first fallback, the `return_void` retry, and a round-trip
property over generated payloads (`hypothesis`-style in Rust is not available; use a table plus a seeded loop).
`csearch-core`: `compile_expr_pattern("printf(\"a b\")")` finds the call; callee mismatch does not match.
Python: a search of `printf("Inside\n");` against a source with one. Then re-run the 34 corpus specs and record the table.

## Left to the builder

The exact error variants, and the property-test loop's size.

## Results

Measured 2026-12-24 by running the 34 specs of `corpus/` with `csearch --spec`, on `main` at `7262f35` (loud skips
in) with the fork at `3faf46d` (before) and at the payload commits (after). Nothing else changed between the runs.

| First outcome | Before | After |
|---|---|---|
| Error `FromSyntaxFailed([String("printf")])` (callee or string in a pattern) | 5 | **0** |
| Runs, 0 matches | 7 | 12 |
| Runs, matches | 3 | 3 |
| Error, pattern fragment `Constant` (char or string constant) | 2 | 2 |
| Error, pattern fragment `ArrayRef` | 3 | 3 |
| Error, pattern fragment `UnaryOp` | 2 | 2 |
| Strict skip stops the run (`allow-skipped` needed) | 12 | 12 |

The 5 that moved are `eqClass03` (`merged_and`, `merged_or`, `two_guards`) and `eqClass07` (`distributive`,
`idempotent`). They now load and search and find nothing, because the target holds the merged or reduced form of the
pattern: an equivalence, so a rule or a pass (roadmap G6), not a parser gap. The `unsupported Constant` errors are
character constants (G4), not strings: strings lower fine. Both `eqClass06` specs (`read_*`, the `increment`
callee) are among the 12 that a strict skip stops, so their callee gap cannot be measured until those skips are
allowed or modelled; the callee parse itself is covered by the unit tests.

Reproduce: `.tmp/run-corpus.sh OUT` (not committed; it loops `csearch --spec` over `corpus/*/*.yml`).
