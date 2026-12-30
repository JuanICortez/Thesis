# Thesis repo notes

Full guide to writing patterns, rules and corpus specs: `docs/notes/rules-and-patterns-guide.md`. Read it before touching either.

Three things that cost time before:

- **Rule direction:** `lhs` is the form in the searched source, `rhs` is the form in the pattern. Rules rewrite the source's e-graph, never the pattern.
- **Rule sides** are one C expression or one C statement (a side ending in `;` or `}`), with `?name` variables. Several statements per side are not supported yet.
- **Running Python from source:** no `python -I` (it drops `PYTHONPATH`), rebuild the git-ignored `_native.abi3.so` when it is stale, and run through `uv` with `pyyaml` and `pydantic`. Commands are in the guide.
