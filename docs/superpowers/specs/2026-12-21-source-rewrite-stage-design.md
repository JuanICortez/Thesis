# Source rewrite stage: built-in ast-grep rules before translation

Date: 2026-12-21. Status: draft for Juan's approval (revised: Rust passes retired, not kept). Follows the throwaway spike on branch `spike-ast-grep-rewrite`.

## Intent

Syntactic normalization (compound assignment, `for`, `do`-`while`, value-position `++`/`--`) should be a YAML rule, not a
hand-written Rust pass, so that adding a transformation is a small file. The cost to avoid is losing spans: a match over
rewritten code must still report the user's original lines and offsets.

## Goals

- A new first stage in `pipeline`: rewrite the C text with built-in ast-grep rules, then translate, normalize, fold and lower as today.
- Every span a user sees (CLI lines, Python offsets, match spans, `skipped` reports, pattern error messages) is in the original text.
- Text that a rule copies verbatim maps back exactly; only synthesized text maps to the whole original construct.
- Rules are internal: embedded in core, run in a fixed order. Nothing in the CLI or Python API changes.
- Retire the Rust passes `desugar_compound_assign`, `desugar_incdec`, `for_to_while` and `do_while_to_while`. The rules reach full
  parity first, and the passes are deleted in the same project, so no function that lowers today stops lowering.
- Remove `hoist_declarations`: a declaration's position does not matter to the PartialOrder (see Design), so the pass has no job left.
- Delete the `normalize` module at the end. With every pass gone (`flatten_blocks` is an identity function), the pipeline is
  rewrite, translate, fold, lower.

## Non-goals

- User-supplied rule files, in the CLI or in Python. (Reverses the earlier "Python supplies rule files" decision.)
- Porting `hoist_declarations` or `flatten_blocks` to YAML. The first is removed, the second is an identity function that is deleted
  with `normalize`. (Reverses the earlier decision that scope passes stay in Rust.)
- Rewriting Rust-side S-expression patterns or rewrite-rule sides (as with constant folding).

## Anti-goals

A span outside the original text or on the wrong line; a rule that changes meaning where the Rust pass would not (for example
`if (c) i = j++;` becoming `if (c) i = j; j++;`); a rewrite loop that does not terminate.

## Why `hoist_declarations` can go

Dependency edges come from reads and writes by name (`subset/summary.rs`): an initialized declaration records a write, an
uninitialized one records nothing, so `Declare x` is an isolated element either way and hoisting it adds no edge. Lowering allocates
slots lazily and builds the function body's `MultiBind` from every name seen once all statements are lowered (`lower_body`), so
declarations need not come first, and nested-block locals are already merged by name, which is what the pass documented as accepted.
The pass's stated purpose, binding slots up front, no longer exists. Removing it also leaves an initialized local as one `Assign` node
with the declaration's own span, and removes the "uninitialized declaration in a loop stays in place" special case.

## Constraints

- ast-grep 0.51.x (0.43 cannot embed: it needs `tree-sitter` 0.26, `treecparser` uses 0.27). Only the `tree-sitter-c` language feature.
- Rules must be valid at build time: they are compiled once (`OnceLock`) and a bad built-in rule is a test failure, not a runtime error.
- `csearch-py` must still build with maturin.

## Approaches considered (span remapping)

1. **Remap at the lowering boundary. Chosen.** Spans in the CAst stay in rewritten-text coordinates; one function remaps the
   finished `LoweredUnit` (`spans` tree and each `Skipped` error span), and the pattern path remaps the one error span it prints.
   `CodeBase`, `spans_of`, the CLI and `CharOffsets` already use the original `src`, so they do not change.
2. Remap the whole CAst at the end of `prepare`. No hidden coordinate system, but needs a mutable walker over every node kind.
3. Carry the map beside the unit and apply it in every consumer. Most explicit, most plumbing.

## Design

- **Module `source_rewrite`** in `csearch-core` (the name `rewrite` is taken by e-graph rules): `SpanMap` (rounds of `EditRecord`
  with `CopySegment`s, `to_original`), `rewrite_source(src) -> Rewritten { text, map }`, built-in rules under
  `source_rewrite/rules/*.yml`.
- **Phases, fixed order**, each run to a fixed point (a round applies the outermost non-overlapping edits, nested ones wait).
  A rule whose guard reads text that another rule rewrites goes in an earlier phase than that rule. Starting order:
  1. `continue_gets_step`. 2. Shape: brace an unbraced loop body, fill a missing `for` condition with `1`.
  3. `for_to_while` (every init/step combination, comma steps and inits left as expressions), `do_while_to_while`,
  `hoist_value_incdec`. 4. `desugar_compound_assign`, `desugar_incdec` (`j++;` to `j = j + 1;`), and a rule that splits a
  statement-level `a, b;` into `a; b;`.
- **Parity rules added to the spike set:** the comma split, body bracing, the `for` variants for a missing init or step, and the
  four `desugar_incdec` rules. Each keeps the Rust pass's guards (identifier-only duplicated operands, block parent only).
- **Template expansion is ours.** ast-grep supplies the match position and length; we expand the `fix` template from capture
  ranges, pasting captures verbatim and recording each as a copy segment. Rules use `$$$X` in the fix for multi-captures.
  Rule metadata (`id`, `fix`) is read from the YAML with a real parser, not the spike's line scanner.
- **Pipeline** (after step 5: rewrite, translate, fold, lower). `prepare_mapped(src) -> (TranslationUnit, SpanMap)`; `prepare(src)` stays as its first element, so existing
  callers and tests are unchanged. `lower_source` uses `prepare_mapped`, lowers, then `LoweredUnit::remap_spans(&map)`.
  `lower_wrapped` (patterns) uses `prepare_mapped` and maps `error.span` through the map before `within`.
- **Syntax errors.** A match whose node lies in or contains an ERROR or missing node is skipped, so a clean function next to an unparseable one is still rewritten. (First written as a whole-file identity; changed during Task 6 because, with the Rust passes gone, that would stop every function in such a file from lowering.)
- **Round limit.** If 16 rounds do not reach a fixed point, stop and keep the text so far (still valid C; the unrewritten
  constructs then lower as `Unsupported`). A test asserts the corpus and every pass's cases reach a fixed point, so the limit is a guard.
- **Order of work.** (1) Remove `hoist_declarations` from `normalize` and update `subset/tests/lower_stmts.rs` (an initialized local
  is a single `Assign`). (2) Take the golden snapshot. (3) Add the rewrite stage and the parity rules. (4) Delete the four passes.
  (5) Delete `normalize` once nothing is left in it, including `flatten_blocks`.
- **Deleting the Rust passes** includes their modules, their entries in the `normalize` table and its ordering notes, and the docs that
  describe them (`normalize/mod.rs`, the CAst plan and status files, README). Their unit tests migrate to rule tests first.

## Testing

- **Snapshot first.** Before any rule is added or pass deleted, record the current pipeline's `dump` for every file in
  `examples/c-samples` and for every case in the four passes' unit tests. This golden set is the oracle; the rules must reproduce it.
- Per rule: the CAst the rules produce equals the golden dump. Where a rule is deliberately better than the Rust pass (a `continue`
  inside an unmodelled `switch` now gets its step), the golden file is updated in the same commit, with the reason.
- Spans: the migrated span tests (copied text exact, synthesized text whole construct, reordered copies, nested rounds), plus
  end-to-end: a CLI search and a Python `from_source` search over code containing each rewritten form report original lines
  and offsets; a skipped function's error span and a pattern error span are original.
- Safety: `if (c) i = j++;` and `if (i) continue;` forms are not broken.

## Left to the builder

File layout inside `source_rewrite/`, the YAML parsing crate for rule metadata (`serde_saphyr` is already in the dependency tree),
removing `crates/csearch-rewrite-spike` once its code and tests have moved, and the exact names above.

## Known limits (accepted)

Each round reparses the whole text, adding to the load cost already accepted in `from-source-cost-accepted`. A step already written
before a `continue` (`n--; continue;` in `for (;n;n--)`) is treated as handled and not doubled. There is no Rust fallback any more:
a construct no rule covers reaches stage 3 as `Unsupported`, as an unhandled construct does today.
