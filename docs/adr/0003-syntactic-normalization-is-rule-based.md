# 0003. Syntactic normalization is rule-based and runs on the C text

- Status: accepted
- Date: 2026-12-21
- Design: `docs/superpowers/specs/2026-12-21-source-rewrite-stage-design.md`
- Plan: `docs/superpowers/plans/2026-12-21-source-rewrite-stage.md`

## Context

Stage 2 was a set of hand-written Rust passes over the CAst (`desugar_compound_assign`, `desugar_incdec`,
`for_to_while`, `do_while_to_while`, `hoist_declarations`). Adding a transformation meant a new pass, its
contract tests and a `PASSES` entry. The passes were also syntactic: each one is a pattern and a replacement.

## Decision

1. The syntactic passes are built-in ast-grep rules (`source_rewrite/rules/*.yml`) that rewrite the C text
   before translation. They run in fixed phases, each to a fixed point. The rules are internal: no CLI or Python
   input changes them.
2. Each rule's `fix` template is expanded by csearch, not by ast-grep, so every verbatim copy is recorded as a
   copy segment. A `SpanMap` takes a span in the rewritten text back to the original: copied text maps exactly,
   synthesized text maps to the whole original construct. It is applied once, at the lowering boundary
   (`LoweredUnit::remap_spans`, and the error span of a pattern), so `CodeBase`, the CLI and Python keep using the
   original source.
3. The Rust passes and the `normalize` module are deleted. A golden snapshot of the prepared CAst for
   `examples/c-samples` and every case from the passes' tests was taken first, and the rules reproduce it.
4. `hoist_declarations` is dropped, not ported. Dependency edges come from reads and writes by name, an
   uninitialized declaration records neither, and lowering allocates slots lazily and binds them once at the
   function body, so a declaration's position changes nothing. An initialized local now lowers to one `Assign`.
5. `flatten_blocks` (an identity function that was never implemented) is dropped with the module.
6. A match whose node is in or contains a syntax error is skipped; the rest of the file is still rewritten.

## Consequences

- A new syntactic transformation is a YAML rule plus a golden case.
- A construct no rule covers reaches stage 3 as `Unsupported` and its function is skipped; there is no Rust fallback.
- Value-position `++`/`--` (`i = j++`) are now modelled, which the Rust passes never did.
- Each rewrite round reparses the whole text, adding to the load cost already accepted for `from_source`.
- A step already written before a `continue` (`n--; continue;` in `for (;n;n--)`) is treated as handled.
- The remap is trusted at one boundary: a new span-bearing field on `LoweredUnit` must be added to `remap_spans`.
