# Compound Statements in Statement Patterns Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `compile_stmts_pattern` (and so the Python `StatementPattern`) accepts `if`, `if`/`else`, `while` and `for` with `?name`, `_` and `...` inside their bodies.

**Architecture:** Stop rejecting `If` and `While` in `crates/csearch-core/src/pattern/mod.rs`, and print the lowered tree with a new renderer that emits pattern syntax for nested bodies (`RecExpr`'s `Display` does not). The engine already matches nested bodies; Python's textual restore of `(var $slot)` and `(call __ellipsis)` already works at any depth.

**Tech Stack:** Rust (`csearch-core`), Python 3.12 (`csearch-py`, pytest), maturin.

**Spec:** `docs/superpowers/specs/2026-12-23-compound-patterns-design.md`

## Global Constraints

- Do not touch `README.md`: it has uncommitted changes of Juan's. Commit by explicit path only (`git add -- <paths>`).
- Do not change `crates/slotted-egraphs` (the fork) or the engine; the order-free exact body form is a separate, later branch.
- A bare `{ ... }` statement stays rejected (`PatternError::Unlowerable`).
- An `if` without `else` means no else branch; `else { ... }` matches any else.
- A block without `...` compiles to positional `(body a b)` for now; pin it with a test, do not fix it.
- Temporary files go in `.tmp/` of the repo root (already ignored); the venv is `.tmp/venv`.
- Comments at most 2 lines; docstrings say what a function does, never why or what was discussed.
- Rust tests: `cargo test -p csearch-core` (a bare `cargo test --workspace` fails on 3 known upstream fork tests).

## Review Focus

- An `if` with no `else` must not match an `if` that has one (and `else { ... }` must match any) — Task 2 tests.
- `if` nested in `while`, and a variable used in both the condition and the body (same slot) — Task 1 tests.
- A body holding only `...` (`{ ... }`) and a `...` inside the else body — Task 1 tests.
- A `for` yields two top-level items (init, then `while`) and no item carries order edges — Task 1 tests.
- A block without `...` is order-sensitive today (`{ y = 2; x = 1; }` misses `{ x = 1; y = 2; }`) — Task 2 pinning test, to be flipped by the order-free-bodies branch.

---

### Task 1: Compile compound statements to pattern syntax

**Files:**
- Create: `crates/csearch-core/src/pattern/render.rs`
- Modify: `crates/csearch-core/src/pattern/mod.rs` (declare `mod render;`, drop `compound_name` and its check, use `render`), `crates/csearch-core/src/pattern/error.rs` (remove the `Compound` variant and its `Display` arm once nothing uses it)
- Test: `crates/csearch-core/src/pattern/tests.rs`

**Interfaces:**
- Consumes: `lower_wrapped` (`pattern/wrap.rs`), which returns the body elements as `Vec<RecExpr<CSubset>>`; `CSubset::Body`, `If`, `While`; `Language::to_syntax` for a node's operator name.
- Produces: `pub(super) fn render(expr: &RecExpr<CSubset>) -> String`, used by `compile_stmts_pattern` for every item. `compile_stmts_pattern` keeps its signature; its `items` now contain nested `(body ...)` text.

- [ ] **Step 1: Write the failing tests** in `pattern/tests.rs` (use the existing `stmts` and `slot` helpers). Replace `compound_statements_are_rejected` with these, each asserting exact `items`, with `w`/`a` the slots of `__w0`/`__a`:
  - `an_if_without_else_has_an_empty_else_body`: `"if (__w0) { __a = 1; }"` → `[format!("(if (var {w}) (body (assign (var {a}) 1)) (body))")]`
  - `an_if_with_else_keeps_both_bodies_and_the_marker`: `"if (__w0) { __a = 1; } else { __ellipsis(); }"` → `[format!("(if (var {w}) (body (assign (var {a}) 1)) (body (call __ellipsis)))")]`
  - `markers_around_a_statement_stay_inside_the_body`: `"if (__w0) { __ellipsis(); __a = 1; __ellipsis(); }"` → `[format!("(if (var {w}) (body (call __ellipsis) (assign (var {a}) 1) (call __ellipsis)) (body))")]`
  - `a_body_of_only_the_marker_is_one_item`: `"if (__w0) { __ellipsis(); }"` → `[format!("(if (var {w}) (body (call __ellipsis)) (body))")]`
  - `a_while_shares_its_slot_between_condition_and_body`: `"while (__w0) { __w0--; }"` → `[format!("(while (var {w}) (body (assign (var {w}) (sub (var {w}) 1))))")]`
  - `an_if_inside_a_while_nests`: `"while (__w0) { if (__a) { __w0--; } }"`; assert the single item starts with `"(while "` and contains `"(if (var "`.
  - `a_for_gives_its_init_then_a_while`: `"for (int i = 0; i < 4; i++) { __a = i; }"`; assert two items, the first starting `"(assign "`, the second `"(while "`.
  - `no_item_carries_order_edges`: over every fragment above, assert no item contains `" < "` (the edge syntax `0 < 1`) and none is the bare word `body`.
  - `a_bare_block_is_still_rejected`: `"{ __a = 1; }"` → `Err(PatternError::Unlowerable(_))`.

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p csearch-core pattern::`
Expected: the new tests FAIL (`Compound` errors), the existing ones pass.

- [ ] **Step 3: Implement `render`** in `pattern/render.rs`: `pub(super) fn render(expr: &RecExpr<CSubset>) -> String`. A subtree with no `Body` anywhere below it prints with `expr.to_string()`. A `Body` node prints `(body` + each child rendered + `)` (just `(body)` when empty), dropping its order edges. Any other node that has a `Body` below it (`If`, `While`) prints `(op` + children rendered + `)`, taking `op` from the first `SyntaxElem::String` of `expr.node.to_syntax()`.

- [ ] **Step 4: Wire it in `pattern/mod.rs`**: delete `compound_name` and the `Compound` check in `compile_stmts_pattern`; build `items` with `render`. Remove `PatternError::Compound` from `error.rs`.

- [ ] **Step 5: Run to verify they pass**

Run: `cargo test -p csearch-core`
Expected: PASS (all of `csearch-core`, including the untouched expression-pattern tests).

- [ ] **Step 6: Commit**

```bash
git add -- crates/csearch-core/src/pattern
git commit -m "Compile if, while and for in statement patterns"
```

---

### Task 2: Python-level search tests and the pinned limit

**Files:**
- Modify: `crates/csearch-py/tests/test_search.py` (the old `test_a_compound_statement_fragment_is_a_pattern_error` now fails)
- Test: `crates/csearch-py/tests/test_searcher.py`

**Interfaces:**
- Consumes: Task 1's `compile_stmts_pattern`; `Searcher.from_source(src).search_stmts(pattern)` returning matches whose `.spans` have `.text` and `.line`.
- Produces: nothing for later tasks.

- [ ] **Step 1: Rebuild the extension and see the old test fail**

Run: `cd crates/csearch-py && VIRTUAL_ENV=$PWD/../../.tmp/venv PATH=$PWD/../../.tmp/venv/bin:$PATH maturin develop && ../../.tmp/venv/bin/pytest -q tests/test_search.py`
Expected: `test_a_compound_statement_fragment_is_a_pattern_error` FAILS (no error raised).

- [ ] **Step 2: Update `test_search.py`:** replace that test with `test_a_bare_block_fragment_is_a_pattern_error` asserting `csearch.compile_stmts_pattern("{ b = 1; }")` raises `csearch.PatternError`.

- [ ] **Step 3: Write the search tests** in `test_searcher.py`, with `IFS = "int f(int a, int c, int d) {\n    if (a > 0) {\n        c = 1;\n        d = 2;\n    } else {\n        c = 3;\n    }\n    if (a > 5) {\n        d = 4;\n    }\n    return c;\n}\n"` (if the extra statements keep a pattern from matching, fix the pattern, not the expected counts, and report it):
  - `test_an_if_with_an_else_matches_only_an_if_with_an_else`: `"... if (?c) { ... ?x = 1; ... } else { ... } ..."` → 1 match whose span line is 2.
  - `test_no_else_in_the_pattern_means_no_else`: `"... if (?c) { ... ?x = 1; ... } ..."` → `[]`, and `"... if (?c) { ?x = 4; } ..."` → 1 match whose span line is 8.
  - `test_a_while_pattern_binds_one_variable_across_condition_and_body`: source `"int g(int n) {\n    while (n > 0) {\n        n = n - 1;\n    }\n    return n;\n}\n"`, pattern `"while (?v > 0) { ?v = ?v - 1; } ..."` → 1 match.
  - `test_a_block_without_an_ellipsis_is_positional_for_now`: source `"int h(int a, int x, int y) {\n    if (a > 0) {\n        x = 1;\n        y = 2;\n    }\n    return x;\n}\n"`; `"... if (?c) { ?l = 1; ?m = 2; } ..."` → 1 match, and the reversed `"... if (?c) { ?m = 2; ?l = 1; } ..."` → `[]`; a one-line comment says the order-free-bodies branch will flip the second assertion.

- [ ] **Step 4: Run to verify they pass**

Run: `cd crates/csearch-py && ../../.tmp/venv/bin/pytest -q`
Expected: PASS, full suite.

- [ ] **Step 5: Commit**

```bash
git add -- crates/csearch-py/tests/test_search.py crates/csearch-py/tests/test_searcher.py
git commit -m "Test compound statement patterns through the Python search"
```

---

### Task 3: Re-run the corpus and record the outcome

**Files:** none committed (the corpus lives on branch `corpus`).

**Interfaces:**
- Consumes: the rebuilt extension from Task 2; the specs on branch `corpus`.
- Produces: a result table in the final report, and an updated memory note.

- [ ] **Step 1: Bring the corpus in without committing it**

Run: `git checkout corpus -- corpus`

- [ ] **Step 2: Run every spec**

Run: `for s in corpus/eqClass*/*.yml; do printf '%-62s %s\n' "${s#corpus/}" "$(PYTHONPATH=crates/csearch-py/python .tmp/venv/bin/python -m csearch --spec $s 2>&1 | grep -m1 -E '^[0-9]+ match|^error')"; done`
Expected: no line contains `compound statements are not supported`. The specs of `eqClass01`, `03` and `09` now either report a match count or fail on a different gap (`ArrayRef`, `UnaryOp`, string constants, `increment`); list which.

- [ ] **Step 3: Remove the corpus from this branch**

Run: `git rm -r -q --cached corpus && rm -rf corpus && git status --short`
Expected: only Juan's `README.md` modification remains.

- [ ] **Step 4: Report** the before/after table (match / no match / error kind) to Juan, and update the memory note `corpus-runner-objective.md` with it.
