# CST → CAst Pipeline — Status Log

What has been built, when, and what is next. The reasoning behind each design
choice is in [`CST_TO_CAST_PLAN.md`](CST_TO_CAST_PLAN.md); this file is
chronological and is expected to go stale. Update it as work lands.

_Split from the plan on 2026-12-10. Entries older than that were carried over
from the plan's inline "done" notes._

---

## Current state (2026-12-10)

| Area | State |
|---|---|
| Stage 1 `translate/` | Done for the modelled subset; widenings are on demand |
| Stage 2 `normalize/` | **Retired 2026-12-21.** Replaced by `source_rewrite/` (built-in ast-grep rules on the C text, ADR 0003); `hoist_declarations` and `flatten_blocks` were dropped. The pass table below is history |
| Stage 3 `subset/` | Done: reaching-defs, `CSubset` growth, function and translation-unit lowering |
| Search | `CodeBase::load`, `search_expr`, `search_statements`, spans — merged to main |
| CLI | `csearch-cli` built and committed (branch `search-cli`) |
| `compile_pattern` | Not started; blocked on the ground-vs-schematic item (see plan, open questions) |
| Rewrite rule set | None written |
| `csearch-py` | Stub: exports `__version__` only |
| Corpus evaluation | Not started |

**Next:** design `compile_pattern`. First check whether the fork's `Pattern` can
express a constant-value match.

---

## Module history

- **2026-08-15** — stages 1 and 2 were originally `src/cast/lower.rs` and
  `src/cast/normalize.rs`, leaving stage 3 as the only top-level stage. They
  moved beside `subset/` so every stage is a top-level module and `cast` rewrites
  nothing. `normalize` became a directory with one file per pass.
- **2026-11-11** — `lower` became a directory (`mod.rs`, `items`, `statements`,
  `expressions`, `ops`, tests per construct family) once it passed 1,100 lines.
  One crate, one `impl ASTBuilder` spread over files; a separate crate was
  rejected.
- **2026-12-09** — stage 3 was `abt.rs`, then `src/abt/`, and is now
  `src/subset/` (it no longer holds an ABT). Its lowering is split into
  `subset/lower/{build,expr,stmt,unit}.rs`. Stage 1 was `src/lower.rs`, then
  `src/lower/`, and is now `src/translate/`. Dated plans under `docs/` were
  updated; older ones still say `abt` (historical, left as is).

---

## Stage 1 — history

### Known bugs, all fixed in migration steps 1–2

- `child_by_field_name("rhs")`: the C grammar field is `right`. Every `a = b`
  assignment panicked. Fixed; `plain_assignment_lowers` pins it.
- The `"identifier" | "pointer_declarator"` branch called `extract_identifier`,
  which asserts `kind == "identifier"`, so `int *p;` panicked. Fixed by
  `unwrap_declarator`, which recurses through pointer/array/function/parenthesized
  declarators and returns `(Identifier, pointer_depth)`.

Two more, both **silent mistranslations** rather than panics:

- `process_expression_statement` matched `assignment_expression` without reading
  the `operator` field, so `a += b` lowered to `a = b`. Now modelled as
  `CompoundAssign`.
- `extract_number` was `text.parse::<i64>().unwrap_or_default()`, so `0x1f`,
  `010`, `42u` and `1.5` all lowered to `0`. Now parses by radix and suffix and
  returns `None` (→ `Unsupported`) for floats and overflow.

### Widening chronology

- **2026-08-22 `if`** — first on-demand widening, because the stage-3 write-set
  walk's whole subject is compound statements; written against the CAst of the
  time it would only have taken the `Unsupported` branch, and its tests would
  have proved nothing.
- **2026-08-22 comparison operators** — right after `if`, since `if (i < 10)` was
  otherwise a modelled `if` around an `Unsupported` condition. The printer's
  precedence table was renumbered and mutation-tested (inverting two levels fails
  two tests); guarded by `comparison_precedence_matches_c` plus round-trip
  entries.
- **2026-08-26 `while`** — for the same reason as `if`: the walk's interesting
  case is a body assignment read by the condition on the next iteration.
  `build_branch` was renamed `build_block`. At this point `for`, `do`-`while`,
  `break` and `continue` stayed `Unsupported`, which made a modelled loop
  routinely hold an unmodelled statement (blunt but safe for the walk, since
  `Unsupported` writes every variable). Three tests that used `while (1) { }` as
  their unmodelled stand-in now use `goto end;`.
- **2026-08-27 compound assignment** — triggered by starting stage 2, which found
  that three of the planned passes had nothing to operate on (`Unsupported`
  discards operands). `AssignOp` added as its own enum.
- **2026-11-04** — TreeCParser integrated as the front end; `translate` maps its
  `Kind` onto the CAst, tests unchanged. See `TREECPARSER_FRONTEND.md`.
- **2026-11-09 `++` / `--` as statements** — `StmtKind::IncDec`; second of the
  three stage-2 blockers.
- **2026-11-11 `for`, `do`-`while`, `break`, `continue`** — all modelled. This
  reversed the 2026-08-26 "`do`-`while` stays `Unsupported`" call; how stage 2
  lowers it was open until 2026-12-07.
- **`TranslationUnit` as `Vec<Item>`** — closed the last silent-drop hole:
  globals, typedefs and unnameable function definitions are reported, not
  dropped.

### Open at stage 1

- A bare `{ .. }` block is `Unsupported`, so `flatten_blocks` has nothing to
  collapse.
- **Non-integer literals:** floats, `char` and overflow are `Unsupported` with a
  test pinning it. Not yet decided whether that is permanent.
- Unnamed parameters (`void f(int)`) make `deconstruct_declarator` return `None`,
  so the whole function is skipped rather than lowered with a wrong arity.
- String constants are not modelled, so `CSubset::Str` is unreachable from C.
- `switch`, `&&`/`||`, `%` and the bitwise operators remain `Unsupported`.
- The round-trip corpus is hand-written; a generated one is open.

---

## Stage 2 — pass status (retired 2026-12-21; see ADR 0003)

| # | Pass | State |
|---|---|---|
| 1 | `split_declarations` | **Removed.** Stage 1 emits one `StmtKind::Declaration` per declarator, so the pass was the identity *correctly*. Guarding the invariant belongs in a stage-1 test |
| 2 | `desugar_compound_assign` | Done 2026-08-27. Mutation-tested three ways: removing the guard, swapping the synthesized operands, dropping the recursion into loop bodies |
| 3 | `desugar_incdec` | Done 2026-11-09. Mutation-tested: removing the guard fails `declines_when_the_target_is_not_a_bare_variable` |
| 4 | `for_to_while` | Done 2026-11-11; mutation-tested five ways |
| 5 | `do_while_to_while` | Done 2026-11-11; became plain `while (c) B` on 2026-12-07 |
| 6 | `hoist_declarations` | Implemented 2026-12-15 (own recursion for loop context; an uninitialized declaration inside a loop stays in place, `keeps_in_place`, Juan's choice, "we will see how it works"). Tests in the file; `lower_stmts` test updated because a declaration with an initializer now lowers to `Declare` then `Assign` |
| 7 | `flatten_blocks` | Blocked on block-as-statement in stage 1 |
| 8 | `hoist_value_incdec` | Recorded 2026-12-05, not written |

`no_pass_is_implemented_yet` was replaced (2026-08-27) by
`the_contract_tests_are_not_vacuous`, which lists the passes that do real work
and asserts each rewrites something in `CORPUS`. When the list matches `PASSES`
in full, it can go.

### How the loop passes evolved

- **2026-11-11** `for_to_while` first declined a `For` when its body held an
  `Unsupported`, when `init` did, or when an init-declared name was declared
  elsewhere in the function. Sibling `for (int i..)` loops both declined, so it
  was changed the same day to rename clashing names to `name_n` via `rename.rs`.
  `do_while_to_while` first became `while (1) { B; if (c == 0) break; }` and also
  renamed a body declaration the condition reads (scoped to the declaration's own
  block). It was mutation-tested six ways.
- **2026-12-05 drafted, 2026-12-07 accepted and implemented** — the "meaning over
  soundness" decision. Removed: `rename.rs` (~390 lines with tests), the `Names`,
  `declared_names`, `count_in_compound` and rename loop in `for_to_while.rs`, the
  capture helpers (`avoid_capture`, `holds_continue`, `variables_in`) in
  `do_while_to_while.rs`, `hoist_declarations` trap 1 (collisions) and the
  shadowing guard in `flatten_blocks`. Both loop passes stopped declining on
  `Unsupported`. `do B while (c)` became `while (c) B` as an experiment (the
  earlier form is at commit `c96d0ec`). Size effect: `for_to_while.rs` ~580 →
  ~250 lines, `do_while_to_while.rs` ~485 → under 100.
- **2026-12-07** shared traversal added as `normalize/walk.rs`; it replaced
  about seven hand-rolled recursions (`rewrite_nested`, `holds_unsupported`,
  `count_in_compound`, both `desugar_in_statement`s, and others).

### Still to update

- `normalize/mod.rs` contract 1 should read "meaning-preserving for search; may
  approximate rare cases", and pass doc comments should lose the "soundness
  trap" sections for traps that no longer apply.

---

## Stage 3 — history

- **2026-08-18** — the original encoding (a vector of tuples, one per closure
  edge) was decided. **2026-08-22** the closure was clarified as one tuple per
  edge. **2026-12-05** the body became a fork `PartialOrder` node and the tuple
  design was superseded; the fork computes the closure.
- **2026-12-07** — write-set summary done as a read/write/effect summary,
  `subset/summary.rs`. Reaching-defs done, `subset/deps.rs` (`dependencies_of`):
  direct edges of every kind, one order per body. The anti-dependence deferral of
  2026-12-05 was superseded. `world` was dropped from the design.
- **2026-12-07 approved, 2026-12-08 implemented** — `CSubset` growth in
  `src/lang.rs` and `src/subset/lower/`. `Fn(Symbol, AppliedId)` added 2026-12-08
  (Juan's call).
- **2026-12-08** — translation-unit lowering: `Unit(PartialOrder)` with no edges
  (Juan's decision; pinned by two tests in the fork, `tests/po_match/searcher.rs`),
  `lower_translation_unit` → `LoweredUnit { expr, spans, skipped, lowered, seen }`,
  skip and report. Design: `docs/superpowers/specs/2026-12-08-translation-unit-lowering-design.md`.

### Search side

- **2026-12-08** (branch `search-first-pattern`) — `codebase/` gained
  `CodeBase::load`, `search_expr` and `search_statements`. A statement pattern
  must cover the whole body and only takes statements whose predecessors are
  consumed, so "any assign" is `["...", p, "..."]`; identical function bodies
  hash-cons into one match. The fork's `Pattern::parse` panics on truncated input
  and substitution brackets; `parse_pattern` in `codebase.rs` guards both (wrong
  arity still returns `Ok(0)`).
- **2026-12-09** — spans built and merged to main (`24fd6bf`, "Spans (#2)").
  `load` writes each node's span into its e-class (`add_with_spans`);
  `search_expr` returns `Match { subst, spans }`; `search_statements` returns
  `StatementMatch { matched: PoMatch, spans: Vec<Vec<Span>> }`, one list per
  non-`...` token. A match is a shape plus *all* its locations: shape-equal
  statements share one class, so two matches of `c = a; d = c;` each report both
  spans (Juan's decision; `docs/notes/2026-12-09-shape-sharing-and-partial-order.md`).
  The final review's one Important finding (constant folding unions `1 + 1` with
  `2`, so `(add ?a ?b)` also reports the `2` span) was resolved as **intended**:
  the match is semantic, the span is the written text of the matched class.
- **2026-12-09** — search CLI built (branch `search-cli`): `crates/csearch-cli`
  (clap), file or `-e` source plus a pattern, `--stmts` for a token list.
  Spec/plan: `docs/superpowers/{specs,plans}/2026-12-09-search-cli*`.
- **2026-12-09** — a proposal to remove constant folding from `CAnalysis::modify`
  to narrow span reports was raised and **withdrawn** the same day. Recorded in
  `docs/superpowers/specs/2026-12-09-spans-design.md`.

### Deferred minors

- Spans review: the `debug_assert_eq!` on `SpanTree`/`RecExpr` child counts is
  compiled out in release, so a short tree would panic on an index (`assemble`
  guarantees the invariant); `an_empty_source_still_loads_with_spans` duplicates
  `an_empty_source_loads`; the `root` never-read warning (believed older than the
  branch, unverified); `StatementMatch` has no `Debug` because the fork's
  `PoMatch` has none.
- Search-first-pattern minors: in `.superpowers/sdd/2026-12-08-search-first-pattern/progress.md`
  (git-ignored, kept).
- CLI: leading-`-` patterns need `--`; statement rows print in line order, not
  token order; errors are debug text; `.tmp/` is not git-ignored.

### Housekeeping

- `crates/slotted-egraphs/` is a vendored fork with a nested `.git`, still
  untracked in this repo. `MultiBind` and `PartialOrder` are Juan's additions.
- Uncommitted: `docs/notes/`, `docs/slotted-egraphs-fork-ideas.md`, the
  search-first-pattern and spans plans and specs, this split.
- Confirm the slot-renaming explanation; run the independent-statements-in-
  either-order case through C source.

---

## Migration order

Sequenced so the build stays green at every step.

1. ~~Move `simplified_ast.rs` → `cast/mod.rs`; move the builder into the lowering
   module unchanged; add `Span` to every node type; fix the two panicking bugs.~~
   **Done** (commit `a0da458`). Nodes are `struct { kind, span }` with variants in
   `StmtKind` / `ExprKind`, so matches never bind a span.
2. ~~Make lowering total: add `Unsupported` variants; replace `_ => Vec::new()`
   and `todo!("Unknown Expression")`.~~ **Done.** 10 tests, including
   `lowering_never_panics_on_awkward_input`.
3. ~~Add `print.rs` + round-trip test.~~ **Done** (`tests/round_trip.rs`, with a
   `print` idempotence check and `the_property_has_teeth`, which fails if the
   comparison ever goes vacuous).
4. Widen stage-1 coverage one node kind at a time, checking field names against
   the vendored `node-types.json` (`tree-sitter-c-0.24.2`). **Ongoing, on demand**
   (decided 2026-08-18). See the widening chronology above.
5. ~~Add normalize passes one at a time, each with its own test.~~ **Done** for
   the unblocked passes; see the pass table.
6. ~~Move slot binding into `subset/`; wire up `SpanTree`; hook spans into
   `CAnalysis`.~~ **Done.**
7. ~~Build the stage-3 encoding: write-set walk (`Unsupported` conservative), then
   scope-aware reaching-defs, then the upload.~~ **Done**; the tuple
   `LanguageChildren` work in the fork was made unnecessary by the
   `PartialOrder` encoding.

---

## Working agreement

Juan works through the plan **one sub-step at a time**, reviewing between each.
Do not implement a whole migration step in one go without checking in.
