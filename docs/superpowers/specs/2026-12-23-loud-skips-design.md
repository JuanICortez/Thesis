# Design: skips must be loud (roadmap G1)

Written 2026-12-23. Status: approved by Juan as step G1 of `2026-12-23-corpus-gaps-roadmap.md` (on branch
`gaps-roadmap`); defaults below are mine where the roadmap left them open.

## Intent and why

A source whose `main` is skipped (any unsupported statement skips the whole function) makes a spec print
`0 matches`, which looks like a real miss. Juan's rule: nothing unsupported is hidden. 14 of the 34 corpus
specs are in this state today.

## Goals, non-goals, anti-goals

**Goals**
- A spec run **fails** when its source has a skipped item, with a message naming the function, the construct
  and the line: `function main skipped: unsupported UnaryOp at line 12`.
- The skipped report is typed (name, construct, line), not a debug string.
- A `config` key opts out, for searches over real code.

**Non-goals**
- No change to what gets skipped, and no new constructs (G3/G4 of the roadmap).
- The Rust `csearch-cli` output stays as it is.
- Preprocessor lines (`preproc_*`, no function name) do not fail a run: they are outside the model by design.

**Anti-goals**
- Hiding a skip anywhere: the opted-out run still prints every skip on stderr.

## Calls (mine; Juan to change)

- **Strict for specs only.** `SearchSpec` fails by default; the flag path of the command line
  (`csearch FILE PATTERN`) keeps skip-and-report, because scanning real firmware will always meet functions we
  cannot lower. `--spec` runs are strict unless the file says `config: allow-skipped: true`.
- Error type: `csearch.SkippedError`, a `CSearchError` (the command line already prints those as `error: ...`
  with exit 1). The message lists every blocking skip and names the opt-out key.
- `Skipped` becomes `(name, kind, line)`; the line is computed in Python from the source's byte offset.
  The native `CodeBase.skipped` returns `(name, kind, start)` with `start` the byte offset in the original source.

## Acceptance

A source with an unsupported statement fails a spec run with the message above; the same spec with
`allow-skipped: true` runs and reports the skip; the flag-path command line is unchanged except that its skip
line now reads `skipped g: goto at line 1`; the 34 corpus specs now fail loudly or run, none prints a bare
`0 matches` for a skipped target.
