# Statement-List Rule Sides in the YAML DSL

**Status:** planned, not designed in detail. Written 2026-12-27 after the category-1 corpus rules (branch `corpus-statement-rules`).

**Goal:** a rule in a search spec can rewrite a *run of statements*, so `if (?c) { return ?a; } else { return ?b; }` can become `if (?c) { return ?a; } return ?b;` (corpus spec `eqClass09/if__if_example02`, which has no rule today).

## Where things stand

- A rule side is one C expression, or, since this branch, one C statement (`compile_side` in `patterns.py`: a side ending in `;` or `}` is a statement). Both compile to one S-expression string.
- The native `RuleSide` already has two forms: `Pattern(String)` and `Statements(Vec<String>)` (the PO splice rules, `rewrite/compile_statements.rs`). Only the JSON rule file reaches the second form; `NativeRule` in `types.py` types `lhs`/`rhs` as `str` only, and `--spec` cannot be combined with `--rules`.

## The change

1. **`NativeRule`**: `lhs` and `rhs` become `str | list[str]`.
2. **`compile_side`**: when a side holds several statements, or a `...` or a splice, it compiles with `compile_stmts` to the token list; a single statement or expression still gives one string. The "exactly one statement" error stays for the single-form cases only.
3. **Both sides must agree on form** (both strings or both lists); mixing them is an error naming the rule, as the Rust side already requires.
4. **Tests first**: a two-statement rhs, a `...` on both sides, a mixed pair rejected, and the `if_example02` rule searched end to end.
5. **Corpus**: add the `if_example02` rule and re-run its spec.

## Open questions (Juan decides before step 2)

- **Splice spelling in C text.** The Rust token is `?e*` (decided 2026-12-15). How is it written inside C? Probably `?e*;` as a statement, but `_Rewriter` in `patterns.py` only knows `?name`, `_` and `...` today. Needed only if a rule must carry a tail of unknown statements; the `if_example02` rule does not need it, so it can wait.
- **Does a side ending in a statement list still need the `;`/`}` test?** A two-statement side ends in `;` or `}` anyway, so the existing test still tells expression from statements. A side that is only `...` is rejected today and should stay so.

## Not in scope

- A side that makes a body longer in the middle of a splice beyond what `rewrite/compile_statements.rs` supports. Check its limits before promising more than `if_example02`.
- Reading statement rules from a YAML file of rules alone (`--rules x.yml` is still not built).

## Constraints

Code analysis uses `ast-grep`; comments are at most 2 lines; docstrings say what the function does; temporary files go in `.tmp/`. Own branch and PR from `main`.
