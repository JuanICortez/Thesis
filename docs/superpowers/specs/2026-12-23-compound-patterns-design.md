# Design: compound statements in C statement patterns

Written 2026-12-23. Status: **approved by Juan 2026-12-23** (approach and the semantic calls below).

## Intent and why

`compile_stmts_pattern` rejects `if` and `while` in a statement fragment (`PatternError::Compound`,
`pattern/mod.rs`). The corpus (`corpus/`, branch `corpus`) showed this blocks 14 of 34 specs, nearly
every control-flow equivalence in `E-Semantic/Examples`. The engine already matches nested bodies
(`2026-12-17-nested-po-patterns-design.md`); only the C-to-S-expression step refuses.

## Goals, non-goals, anti-goals

**Goals**
- A statement pattern may contain `if`, `if`/`else` and `while`, with `?name`, `_` and `...` inside
  their bodies, e.g. `if (?c) { ...; ?x = ?y; ... }`.
- `for` loops work through their lowering to `while`.

**Non-goals**
- A bare `{ ... }` block as a statement stays rejected (stage 2 does not flatten blocks yet).
- Other unsupported nodes in patterns (`ArrayRef`, `UnaryOp`, string constants) and the source-load
  failure on `increment` are separate gaps.
- No change to the engine, the fork, or the Python marker scheme.

**Anti-goals**
- Changing what any existing pattern matches. Patterns without compound statements compile exactly as today.

## Approaches

1. **Stop rejecting `If` and `While` in Rust (chosen).** The nested `Body` already prints as
   `(body ... )`; Python's textual restore of `(call __ellipsis)` to `...` works at any depth.
2. A structured pattern tree instead of strings: far more code for the same result.
3. Parse blocks in Python: breaks the decision that Rust owns surface syntax and Python only
   substitutes slots and marks `...`.

## Semantics (Juan's decisions)

- Matching over compound bodies should **always** be partial-order matching (Juan, 2026-12-23): a
  block without `...` means "exactly these statements, in any valid order"; with `...`, "these
  statements among others". **Not true of the engine today**: a body pattern without `...` is
  positional (nested-patterns spec, 7.2), so `if (?c) { y = 2; x = 1; }` does not match
  `if (c) { x = 1; y = 2; }` (probed 2026-12-23). The order-free exact form is a separate branch
  (a fork change with an explicit marker, so existing `(body a b)` patterns keep their meaning).
  **This branch ships the interim**: blocks without `...` compile to positional `(body ...)` and the
  limit is pinned by a test; the C layer needs no change when the other branch lands.
- An `if` **without** `else` means no else branch (it lowers to an empty else body). To match any else,
  write `else { ... }`.
- A `for` header declaration (`int i = 0`) may land outside the loop after lowering; check during
  the plan and report, do not decide here.

## Verified before writing (read/run)

- `csearch-cli` matches `(if ?c (body ... (assign ?x 1) ...) ?e)`, the positional
  `(body (assign ?x 1) (assign ?y 2))`, and `(if ?c (body (assign ?y 4)) (body))` for an else-less `if`.
- `(while ?c ?b)` matched both a `for` and a `while` line.
- Lifting the check (spike, reverted) prints nested bodies with `RecExpr`'s `Display`, which is **not**
  pattern syntax there: it includes order edges (`(body a b 0 < 1)`) and prints an empty else body as a
  bare `body`. The compile step needs its own printer for nested bodies (`(body a b)`, `(body)`).
- A `for` lowers to two top-level items: the init as a statement, then the `while`
  (`(assign i 0)`, `(while (lt i 4) (body ...))`). The header declaration therefore does land outside the loop.
- A bare `{ ... }` statement already fails with `Unlowerable`, so it stays rejected.

## Acceptance

Compile tests for `if`, `if/else`, `while`, `for`, nested compound statements and `...` in bodies;
a Python-level search test; the `eqClass01`, `eqClass03` and `eqClass09` corpus specs move from
"compile error" to running (some may then hit the other gaps above).
