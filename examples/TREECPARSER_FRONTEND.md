# treecparser as the stage-1 front end, and AST storage

Status as of 2026-11-04. Recommendation 1, sub-steps 1 and 2 are implemented: `translate/` drives treecparser's `Lifter`
per top-level item and maps `Kind` onto the CAst; the prerequisites are met and `tree-sitter` is `0.27.1` here. The
stage-1 test module is unchanged. Sub-step 3 (widenings) is under way: `i++`/`i--` as statements (`StmtKind::IncDec`) landed 2026-11-09; unnamed parameters, `DoWhile` and `For` are still open.

`~/Tests/Tree-Sitter/TreeCParser` is a tree-sitter-c parser that lifts the CST into a pycparser-style typed AST
(`treecparser::ast::Kind`) and prints it back to C. Its own counterpart document is `CSEARCH_INTEGRATION.md` there.

## Recommendation 1: use it upstream of `translate/`, not instead of the CAst

```
tree-sitter CST → treecparser::ast::Kind → translate → CAst → normalize → abt
```

Replacing the CAst with `Kind` would undo settled decisions: `Kind` models C types fully, keeps operators as
`op: String` (so `&&` sits beside `+`), and carries constants as text. The CAst models no types, uses the closed
`BinOp`/`AssignOp` enums and excludes `&&`/`||`. Those stay.

What `translate/` gains by reading `Kind` instead of the CST:

- Declarator inversion is done and tested against pycparser. `void f(int)` arrives as a parameter
  `Decl { name: None, .. }`, so open decision 2 (unnamed parameters) becomes purely a CAst representation question.
- Grammar trivia disappears (the `else_clause` wrapper, field-name lookups); lowering becomes a match on a typed
  enum.
- Preprocessor lines and `extern "C"` are handled; Ghidra dumps parse (only relevant if csearch targets
  decompiled code).
- `Constant { value }` is raw text, so the radix parsing and "never `as`" rule stay in `translate/` unchanged.

Prerequisites, all on the treecparser side (see its document):

1. A per-node `Kind::Unsupported`. Today one unsupported node drops the whole function, which breaks the stage-1
   contract that the function survives with a local `Unsupported`.
2. A first commit in that repo.
3. The same `tree-sitter` version (`0.27.1` there, `0.26.9` here).

Then, as separate sub-steps here:

1. Add treecparser as a path dependency and re-point `build_translation_unit` at `Kind`, keeping the CAst and every
   current stage-1 test unchanged. `tests/round_trip.rs` is the oracle: it must pass untouched.
2. Map treecparser's `Kind::Unsupported { ts_kind }` to the CAst `Unsupported { kind }` with the same node-kind
   string, so existing tests that match on `kind` keep working.
3. Only after that, use the new information (unnamed parameters, `DoWhile`, `For`) as on-demand widenings, each
   with its own decision.

Alternative if csearch will never see messy or decompiled input: skip the dependency and copy only the declarator
inversion from treecparser's `lift/decl.rs` into `translate/`.

## Recommendation 2: keep the CAst as an owned `Box` tree

An arena of ids pays off only when nodes need handles that outlive one traversal. That does not happen here:

- Stage 2 passes are owned-tree rewrites (tree in, tree out), as `desugar_compound_assign` already is.
- The e-graph is already the id-based, hash-consed store. A CAst arena would duplicate it one stage earlier, with
  no consumer.
- Compound statements are atomic, so every def-site in the stage-3 analysis is a top-level statement of the body.
  An index into `body.statements` is a stable handle for the write-set walk, reaching definitions and the closure.
- Spans already serve provenance in search results (open decision 7).
- Analysis keys on `Identifier` by name; treecparser's measurements show `String` names are not a cost worth
  interning at these sizes.

Revisit only if a stage-2 pass must mutate one node while holding a reference to a distant one. The closest
candidate, `hoist_declarations`, works as "collect names first, then rebuild".
