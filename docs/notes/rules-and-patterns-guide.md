# Writing patterns and rules: what we learned

Written 2026-12-27 while adding the category-1 corpus rules. Everything here was run, not assumed, unless marked *unchecked*.

## 1. The one idea that is easy to get backwards

**Rules rewrite the searched source's e-graph, never the pattern.** The pattern is matched against the e-graph the source (plus rules) produced. So:

- `lhs` is the form that **appears in the source** (the target file).
- `rhs` is the form that **appears in the pattern**.
- The e-graph is undirected once the rule fires, so one direction is enough. A rule written pattern-to-source finds nothing (the first `two_guards` attempt gave 0 matches for exactly this reason).

Check before writing a rule: which shape does the target file have, and which does the pattern have?

## 2. Search spec layout (`csearch --spec file.yml`)

```yaml
config: {allow-skipped: false}   # optional; true = search the rest when a function is skipped
source: {filepath: x.c}          # or {embedded: "int f() {...}"}; relative paths resolve from the YAML folder
pattern:
  statement: |                   # or `expression: "?a + 2"`
    ...
    x = x * 2;
    ...
rules:                           # optional
  - name: my-rule
    lhs: "if (?a && ?b) { ?s; }"
    rhs: "if (?a) { if (?b) { ?s; } }"
```

A skipped function (an unsupported construct) makes the run **fail** by default and names the construct and line. A `0 matches` therefore means the search ran.

## 3. Patterns

- Holes: `?name` (a named variable), `_` (anonymous), `...` (any statements, statement patterns only).
- **Bare identifiers in a pattern are variables too.** A name that is declared outside the region over-matches. The "outside names are literal" idea is not expressible.
- A statement pattern **without a leading `...` is anchored at the start of the body**. Corpus patterns therefore start and end with `...`.
- Blocks without `...` are positional: `{ a; b; }` matches only `a` then `b`, in that order (order-free blocks are a planned fork change, G5).
- An `if` pattern has an else body even when you wrote none: `if (c) { s; }` compiles to `(if c (body s) (body))`.

## 4. Rule sides

- A side is **one C expression** or **one C statement**, with `?name` variables. `_` is rejected in rules.
- A side that ends in `;` or `}` is a statement; anything else is an expression (`compile_side` in `csearch/patterns.py`).
- A variable standing for a statement is written `?s;` inside the braces. `{ ?s }` without the `;` is a syntax error.
- `?s;` in `{ ... }` binds **one statement**, not a whole block. A rule over `{ ?s; }` should not fire on a block of two statements (*unchecked*, inferred from the compiled `(body ?s)`).
- Every variable on the rhs must appear on the lhs, or the rule is rejected (`RuleError`).
- Not built: a side with **several statements**, or with `...` or a splice. The error says "exactly one statement". Plan: `docs/superpowers/plans/2026-12-27-statement-list-rule-sides.md` (needed by `eqClass09/if__if_example02`).
- Compiled form of a few sides, to learn the node names (`if`, `body`, `and`, `or`, `gt`, `lt`, `ge`, `return`, `call`, `str`, `var`):

| C side | S-expression |
|---|---|
| `if (?a && ?b) { ?s; }` | `(if (and ?a ?b) (body ?s) (body))` |
| `if (?a) { if (?b) { ?s; } }` | `(if ?a (body (if ?b (body ?s) (body))) (body))` |
| `if (?a) { ?s; } else if (?b) { ?s; }` | `(if ?a (body ?s) (body (if ?b (body ?s) (body))))` |
| `printf("Inside\n")` | `(call printf (str "Inside\\n"))` |

To see what any fragment compiles to:

```python
from csearch.patterns import StatementPattern
print(StatementPattern("if (?a) { ?s; }", wildcards=False).compile())   # wildcards=False = a rule side
```

## 5. Soundness is the rule author's job

- Rules are applied as written. Nothing checks side effects. Factoring `(a && b) || (a && c)` into `a && (b || c)` evaluates `a` once instead of twice: fine for pure comparisons, wrong if `a` has side effects.
- `&&` and `||` lower as plain binary nodes, so **no rule may reorder their operands** (short-circuit order is not modelled).
- No speculative conditions: a side condition (`when`) is added only when a real spec needs it. Loop interchange and loop-invariant `if` hoisting are the first cases that do (corpus triage, category 2).
- Equivalences are user rules, not stage-2 passes. Passes may only normalize.

## 6. Corpus workflow (`corpus/`)

- One YAML spec per (pattern file, sibling file). The pattern is the region between `// Start Semantic Matching` and `// End Semantic Matching`, wrapped in `...`.
- When a spec shows `0 matches`, first decide *why* before writing a rule. The triage of 2026-12-27 found five causes: a plain rule (6 specs), a rule with a side condition (3), facts from outside the region such as `i = 0` declared above it (7), a corpus file that is not equivalent as written (1), and a different callee body (2). Only the first kind is a rule.
- 2026-12-30, switch rewrite (ADR 0005): `print_example02` goes from `unsupported Switch` to 1 match; `assign_example03` loses the same error and now shows 0 matches (a different gap); the other 32 specs are unchanged. `else { if .. }` matches an `else if` pattern.
- After adding a rule, also run a **negative check**: the same rule with a pattern that should *not* match must give 0 matches.

## 7. Running things

- `python -I` **ignores `PYTHONPATH`**. Do not use it to run the package from source.
- The in-tree `crates/csearch-py/python/csearch/_native.abi3.so` is git-ignored and goes stale. Rebuild with `cargo build --release -p csearch-py`, then copy `target/release/lib_native.so` over it. Stale `.so` files fail in odd ways (missing attributes).
- No installed `csearch`; the sandbox Python lacks `pydantic`. Run with `uv`:

```bash
export PYTHONPATH=$PWD/crates/csearch-py/python
uv run --no-project --python 3.12 --with pytest --with pyyaml --with pydantic python -m pytest crates/csearch-py/tests -q
uv run --no-project --python 3.12 --with pyyaml --with pydantic python -m csearch --spec corpus/eqClass03/two_guards__two_guards_example02.yml
```

- Baseline: `tests/test_searcher.py::test_a_skipped_item_has_a_name_and_an_error` fails on main (stale after the loud-skips change). Everything else passes (239 on 2026-12-27).
- Always search test output for `has overflowed|SIGABRT` and check the totals, not only the exit code.
