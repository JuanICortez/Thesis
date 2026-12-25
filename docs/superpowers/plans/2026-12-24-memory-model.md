# Memory Model (addresses, dereferences, arrays) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `&e`, `*e` and `a[i]` (as `*(a + i)`) load as ordinary e-graph expressions, patterns can use them, and statement dependencies stay sound in their presence.

**Architecture:** Two new CAst expression kinds (`AddrOf`, `Deref`) become two new `CSubset` nodes (`addr`, `deref`). A source-rewrite rule turns `a[i]` into `*(a + i)`. `translate/` records each name's storage kind (scalar, pointer, array rank) from treecparser's declarator in a per-function table. The statement summary gains memory places (cells, regions, `Unknown`) fed by a per-function pre-pass (`MemoryFacts`, which reads that table), and the dependency sweep expands them against that universe.

**Tech Stack:** Rust (`csearch-core`, ast-grep rule YAML), PyO3/maturin and pytest for the end-to-end tests.

**Spec:** `docs/superpowers/specs/2026-12-24-memory-model-design.md`

## Global Constraints

- Branch `memory-model` (off `main` at `e0596f7`). The fork is NOT touched; a task that seems to need a fork change stops and is ruled in the ledger.
- Test baseline: `cargo test --workspace` fails only the 3 known fork tests (`arith2::redundancy_matching_bug2`, `arith2::redundancy_matching_bug3`, `lambda::redundancy_matching_bug`); pytest fails only `test_a_skipped_item_has_a_name_and_an_error` unless already fixed on `main`. A run counts only if the passed plus failed totals match the previous run: grep the output for `has overflowed` and `SIGABRT` as well as `FAILED`.
- No C types in the CAst or ABT (the storage table is a role of a name, read only by the summary and the sweep, never part of an expression); no fixpoint over statements, no CFG, no SSA; `&&` / `||` operands are never reordered.
- Every unsupported construct is an explicit, named error (`UnsupportedError { kind, span }`); nothing is skipped silently and no opaque statement is added.
- Place names: a region is the `Identifier` `*<base>`, `Unknown` is the `Identifier` `*`, a cell is the variable's own name. `*` cannot occur in a C identifier, so these never collide.
- Call-argument rule (spec, "Call arguments"): a `Scalar` variable touches nothing; a `Pointer` variable or a name with no table entry touches `Unknown`, every cell and every region; an `Array` name touches its region.
- Storage default: a name absent from the table is a pointer. Patterns add no code for this: a fragment's table comes from its own declarations, and the dependency calculation is not made optional for patterns unless Task 8's ruling reaches the last resort.
- Code analysis uses `ast-grep`; comments are at most 2 lines; docstrings say what the function does, nothing else; temporary files go in `.tmp/`.

## Review Focus

- `scanf("%d", &x); y = x;` keeps `y = x` after the call; `*p = 1; z = y;` keeps the order when `p` was initialised from `&y` (`y` is a cell, so the store reaches it). Pinned in Tasks 4 and 6.
- Storage kinds: `int *p` is `Pointer`, `int a[]` and `int a[10]` are `Array(1)`, `int m[3][3]` is `Array(2)`, `int *a[3]` is `PointerArray(1)`, `int (*p)[3]` is `Pointer`; `f(n)` with a `Scalar` `n` touches nothing. Pinned in Tasks 3b, 5 and 6.
- Two accesses through two region names commute; an access through a pointer orders against both and against every address-taken variable. Pinned in Task 6.
- A pointer parameter and a global pointer never become regions, so `*q = 1; y = *r` stays ordered. Pinned in Tasks 4 and 6.
- `*(i + a)`, `*(a + i * 2)` and `*(a + b)` (two region names) classify as the spec says. Pinned in Task 4.
- `m[i][j]` on `int m[3][3]` is precise on region `m`; on `int *a[3]` the outer access is a pointer access. Pinned in Task 4.
- `a[i][j]`, `a[b[i]]`, `(p + 1)[0]`, `f(x)[i]`, `i[a]` rewrite with the right grouping and map back to the original spans. Pinned in Task 3.
- `&5`, `&(a + b)`, `int a[n]`, `int a[3] = {1,2,3}`, `a[i++]`, `*p++` and `a[f()] += 1` are named errors, never a silent skip or a wrong node. Pinned in Tasks 1 and 7.
- A pattern's classification never claims more independence than the code around it. Pinned in Task 8.

---

### Task 1: CAst nodes and translation

**Files:**
- Modify: `crates/csearch-core/src/cast/mod.rs` (`ExprKind`, `collect_in_expression` around line 467), `cast/print.rs`, `cast/dump.rs`, `fold.rs`, `translate/expressions.rs`, `translate/statements.rs`, `subset/summary.rs` and `subset/lower/expr.rs` (only the arms that keep them compiling, see Step 4)
- Test: `crates/csearch-core/src/translate/tests/` (the file holding the expression translation tests), `cast/print.rs` tests

**Interfaces:**
- Produces: `ExprKind::AddrOf(Box<Expression>)`, `ExprKind::Deref(Box<Expression>)`. Translation: `UnOp::AddrOf` of a `Kind::Id` or of a `UnOp::Deref` becomes `AddrOf`; `UnOp::Deref` becomes `Deref`; `AddrOf` of anything else is `ExprKind::Unsupported { kind: "AddrOf" }`. An assignment whose left side is neither `Variable` nor `Deref` is `StmtKind::Unsupported { kind: "assign_target" }`.

- [ ] **Step 1: Write the failing tests** (translation level, following the existing tests' helper): `*p` translates to `Deref(Variable p)`; `&x` to `AddrOf(Variable x)`; `&*p` to `AddrOf(Deref(Variable p))`; `&5` and `&(a + b)` give `Unsupported` with kind `AddrOf`; `*p = 1;` and `x = 1;` stay `Assign`, `f() = 1;` and `5 = x;` become `Unsupported` kind `assign_target`; the CAst printer round-trips `*p = &x;` and `y = *(a + i);` (print then translate gives an equal tree).
- [ ] **Step 2: Run** `cargo test -p csearch-core translate cast::print` — expect the new tests to fail (`AddrOf` not defined).
- [ ] **Step 3: Implement** the variants and their printing and dump forms; the printer parenthesises a sum under `*`. Add the translation arms and the assignment-target check in `build_assignment`.
- [ ] **Step 4: Keep the build green.** The exhaustive matches in `fold.rs` (fold the inner expression), `cast/mod.rs` (`collect_in_expression` recurses), `subset/summary.rs` (`walk_expression`: temporarily `touch_everything` for the two kinds) and `subset/lower/expr.rs` (return `UnsupportedError` with kind `"AddrOf"` / `"Deref"`) get arms; Tasks 2 and 5 replace the last two.
- [ ] **Step 5: Run** the same command and then `cargo test -p csearch-core` — expect PASS.
- [ ] **Step 6: Commit** `git add crates/csearch-core && git commit -m "Translate & and * into the CAst"`.

### Task 2: The ABT nodes and their lowering

**Files:**
- Modify: `crates/csearch-core/src/lang.rs` (add to `CSubset`), `subset/lower/expr.rs`
- Test: `crates/csearch-core/src/subset/tests/lower_expr.rs`, `lang.rs` tests

**Interfaces:**
- Consumes: Task 1's `ExprKind::AddrOf` / `Deref`.
- Produces: `CSubset::Addr(AppliedId) = "addr"` and `CSubset::Deref(AppliedId) = "deref"`.

- [ ] **Step 1: Write the failing tests:** lowering `int f(int p) { return *p; }` gives a `Return` whose child is `Deref` of a `Var`; `&x` gives `Addr(Var)`; `*p = 1;` gives `Assign` whose left child is `Deref`; the S-expression printed for `*(a + 1) = 2;` is `(assign (deref (add (var $a) 1)) 2)` up to slot names (use the helper the neighbouring tests use for printed shape); `Pattern::<CSubset>::parse("(deref (addr ?a))")` parses.
- [ ] **Step 2: Run** `cargo test -p csearch-core lower_expr lang::` — expect the new tests to fail.
- [ ] **Step 3: Implement** `Addr` and `Deref` in `define_language!` and replace the two placeholder errors in `lower_expression` with `assemble(CSubset::Addr(placeholder()), span, vec![lowered_operand])` and the same for `Deref`.
- [ ] **Step 4: Run** the same command and `cargo test -p csearch-core` — expect PASS.
- [ ] **Step 5: Commit** `git commit -am "Lower addr and deref into the e-graph language"`.

### Task 3: `a[i]` becomes `*(a + i)` by source rewrite

**Files:**
- Create: `crates/csearch-core/src/source_rewrite/rules/index_to_deref.yml`
- Modify: `crates/csearch-core/src/source_rewrite/rules.rs` (constant plus a new last phase)
- Test: `crates/csearch-core/src/source_rewrite/rule_tests.rs`

**Interfaces:**
- Produces: a rule `id: index-to-deref`, `language: c`, `rule: { kind: subscript_expression, pattern: $A[$I] }`, `fix: "*(($A) + ($I))"`, in its own phase after the phase holding `DESUGAR_COMPOUND_ASSIGN` (so `a[i] += 1` is desugared first). The fix parenthesises both operands so the grouping is right for any `A` and `I`.

- [ ] **Step 1: Write the failing tests** using the existing rule-test helper: `a[i]` rewrites to `*((a) + (i))`; `a[i][j]` to `*((*((a) + (i))) + (j))`; `a[b[i]]` rewrites both levels; `(p + 1)[0]`, `f(x)[i]`, `i[a]` and `a[i ? 1 : 2]` keep their grouping (assert the rewritten text parses and, through `crate::testing::lower`, lowers to the expected `deref` / `add` shape); `int a[10];` and `int a[3][3];` are unchanged; a rewritten source's spans map back to the original `a[i]` text (use the span-map assertion the other rule tests use).
- [ ] **Step 2: Run** `cargo test -p csearch-core source_rewrite` — expect the new tests to fail.
- [ ] **Step 3: Implement** the YAML and register it as the last phase in `PHASES`.
- [ ] **Step 4: Run** the same command and `cargo test -p csearch-core` — expect PASS (existing corpus-style tests may print different text for indexed code; update only expectations that name `ArrayRef`, each with a ledger note).
- [ ] **Step 5: Commit** `git add crates/csearch-core && git commit -m "Rewrite a[i] to *(a + i) in the source stage"`.

### Task 3b: Storage kinds in the CAst

**Files:**
- Modify: `crates/csearch-core/src/cast/mod.rs` (`Storage`, `Function.storage`), `translate/items.rs` and `translate/statements.rs` (read the declarators), every place that builds a `Function` literal (find them with `ast-grep run -l rust -p 'Function { $$$ }' crates`)
- Test: `crates/csearch-core/src/translate/tests/` (the function-translation tests)

**Interfaces:**
- Produces: `pub enum Storage { Scalar, Pointer, Array(usize) }` and `Function.storage: HashMap<Identifier, Storage>` (`Default` empty, so hand-built functions need no table). Reduction of treecparser's declarator: outermost `TypeDecl` is `Scalar`; outermost `PtrDecl` is `Pointer`; a chain of `n` consecutive `ArrayDecl` is `Array(n)`. A name declared more than once with different kinds is recorded as `Pointer`. Parameters and every declaration in the body (nested blocks included) are recorded. The declarator's other shape is dropped as before.

- [ ] **Step 1: Write the failing tests** (translate the C source with the existing helper and read `function.storage`): `int f(int n, int *p, int a[], int m[3][3], int **pp)` gives `Scalar`, `Pointer`, `Array(1)`, `Array(2)`, `Pointer`; a body with `int x; int b[10]; int *q = &x; int u, *v; int *w[3]; int (*r)[3];` gives `Scalar`, `Array(1)`, `Pointer`, `Scalar` and `Pointer` for `u` and `v`, `Array(1)` for `w`, `Pointer` for `r`; a name declared `int x;` in one block and `int *x;` in another is `Pointer`; an undeclared global is absent; a function with no declarations has an empty table.
- [ ] **Step 2: Run** `cargo test -p csearch-core translate` — expect FAIL (`Storage` missing).
- [ ] **Step 3: Implement** the enum, the field, the declarator reduction (one small function over `Kind`) and the recording in the parameter and declaration paths; give every `Function` literal `storage: Default::default()` or the translated table.
- [ ] **Step 4: Run** the same command and `cargo test -p csearch-core` — expect PASS.
- [ ] **Step 5: Commit** `git add crates/csearch-core && git commit -m "Record each name's storage kind from its declarator"`.

### Task 4: The per-function memory facts

**Files:**
- Create: `crates/csearch-core/src/subset/memory.rs` (add `mod memory;` in `subset/mod.rs`)
- Test: `crates/csearch-core/src/subset/tests/memory.rs` (register in `subset/tests/mod.rs`)

**Interfaces:**
- Consumes: `Function.storage` (Task 3b).
- Produces:
  ```rust
  #[derive(Debug, Clone, Default, PartialEq, Eq)]
  pub struct MemoryFacts { pub cells: HashSet<Identifier>, pub bases: HashSet<Identifier>, storage: HashMap<Identifier, Storage> }
  impl MemoryFacts {
      pub fn of_function(function: &Function) -> MemoryFacts;
      pub fn storage_of(&self, name: &Identifier) -> Option<Storage>;
      pub fn is_region(&self, name: &Identifier) -> bool;
      pub fn is_cell(&self, name: &Identifier) -> bool;
      /// How `expression`, the operand of a deref, is addressed.
      pub fn access(&self, operand: &Expression) -> Access;
  }
  pub enum Access { Region(Identifier), Pointer }
  ```
  `cells` holds `x` for every `AddrOf(Variable x)`; `bases` holds every variable leaf of every deref operand (flattened over `Add` and `Sub`) plus every `Array` name; `is_region(name)` is true exactly when `storage_of(name)` is `Array(_)`. `access` flattens the operand over `Add` and `Sub`; a leaf is an address into region `a` at level k when it is the region name `a` (level 0) or a `Deref` of an address into `a` at level k-1 with k below `a`'s rank. Exactly one such leaf means `Access::Region(a)`, otherwise `Access::Pointer`. `MemoryFacts::default()` has no storage, so everything is `Pointer`.

- [ ] **Step 1: Write the failing tests** (build the `Function` from C source with the helper in `crate::testing`): `int a[10]; a[0] = 1;` after the rewrite makes `a` a region base; a parameter `int a[]` is a region too; a parameter `int *p` used as `*p` is a base but not a region; `int *p; p = &x; *p = 1;` makes `p` a pointer (no assigned-base analysis: its kind decides) and `x` a cell; `int *p = &y; *p = 1;` makes `y` a cell; an undeclared `g` used as `*(g + 1)` is a base, not a region; `access` of `a + i`, `i + a`, `a + i * 2` is `Region(a)`; of `a + b` with both regions, of `p + 1` with `p` a pointer, and of a leaf that is a deref of a region name with rank 1 (`*(a + i)` inside `*(*(a + i) + j)` on `int *a[3]`) is `Pointer`; on `int m[3][3]` (rank 2) the same shape is `Region(m)`; `default()` gives `Pointer` for `a + i`.
- [ ] **Step 2: Run** `cargo test -p csearch-core subset::tests::memory` — expect FAIL (module missing).
- [ ] **Step 3: Implement** `MemoryFacts::of_function` as one walk over the body (every nested compound, `for` clauses included), copying the storage table, and `access` with the level rule.
- [ ] **Step 4: Run** the same command — expect PASS.
- [ ] **Step 5: Commit** `git add crates/csearch-core && git commit -m "Classify cells, bases and regions per function"`.

### Task 5: Places in the statement summary

**Files:**
- Modify: `crates/csearch-core/src/subset/summary.rs`
- Test: `crates/csearch-core/src/subset/tests/summary.rs`

**Interfaces:**
- Consumes: `MemoryFacts`, `Access` (Task 4).
- Produces: `NameSet::is_pointee(&self) -> bool` (a new private flag `pointee`, merged by `union`); `pub fn of_statement_with(statement: &Statement, facts: &MemoryFacts) -> Summary` and `pub fn of_compound_with(compound: &Compound, facts: &MemoryFacts) -> Summary`. `of_statement` and `of_compound` stay and call the `_with` forms with `&MemoryFacts::default()`.

Rules (the spec's table). A region place is `Identifier("*<base>")`; `Unknown` is `Identifier("*")`; "pointee" means the flag, which the sweep expands to `Unknown`, every cell and every region.
- Value `Deref(e)`: reads gain what `e` reads, plus the region place (`Access::Region`) or the pointee flag (`Access::Pointer`).
- Target `Deref(e)` of an `Assign`: reads gain what `e` reads; writes gain the region place or set the pointee flag. A `Variable` target is unchanged.
- Value `AddrOf(..)` outside a call argument reads only what its operand's leaves read, and touches no memory.
- A `Call`: an effect; each argument is walked for its reads and also classified: `AddrOf(Variable x)` adds `x` to reads and writes; a `Variable` that `is_region` adds its region place to reads and writes; a `Variable` of `Scalar` storage touches nothing beyond its own read; any other `Variable` (`Pointer` storage or no table entry), any `Deref`, and any `AddrOf(Deref(e))` whose `e` is `Access::Pointer` sets pointee on reads and writes; `AddrOf(Deref(e))` with `Access::Region(a)` touches region `a`; `Int` and `String` touch nothing; a `BinaryOp` argument classifies each side.

- [ ] **Step 1: Write the failing tests**, one per row: `*(a + i) = v` writes `{*a}` and reads `{a, i, v}` with `a` a region; `y = *(a + i)` reads region `*a`; `*p = v` with `p` a pointer has `writes.is_pointee()`; `y = *p` has `reads.is_pointee()`; `f(&x)` writes and reads `x` and is an effect; `f(a)` with `a` a region writes `*a`; `f(n)` with `n` a `Scalar` touches no memory and only reads `n`; `f(q)` with `q` a `Pointer` parameter, and `f(g)` with `g` undeclared, set pointee on both; `f(1, "s")` touches no memory; `p = &y` writes only `p`; `f(&*(a + 1))` touches `*a`. All use `of_statement_with` and facts built with `MemoryFacts::of_function`.
- [ ] **Step 2: Run** `cargo test -p csearch-core subset::tests::summary` — expect the new tests to fail.
- [ ] **Step 3: Implement** the flag, `is_pointee`, the `_with` entry points (thread `&MemoryFacts` through `walk_*`), replace Task 1's temporary `touch_everything` arms with the rules above, and keep `record_target`'s "not a variable" fallback only for targets that are neither `Variable` nor `Deref`.
- [ ] **Step 4: Run** the same command and `cargo test -p csearch-core` — expect PASS.
- [ ] **Step 5: Commit** `git commit -am "Track cells, regions and Unknown in the statement summary"`.

### Task 6: The dependency sweep expands places

**Files:**
- Modify: `crates/csearch-core/src/subset/deps.rs`
- Test: `crates/csearch-core/src/subset/tests/deps.rs`

**Interfaces:**
- Consumes: `of_statement_with`, `NameSet::is_pointee`, `MemoryFacts` (Tasks 4 and 5).
- Produces: `order_of(statements: &[Statement], declared: &HashSet<Identifier>, facts: &MemoryFacts) -> Order`; `dependencies_of(function: &Function) -> Dependencies` builds `MemoryFacts::of_function(function)` once and passes it down `analyze`. `expand` turns a pointee set into: `Unknown`, every name in `facts.cells`, and `*<b>` for every `b` in `facts.bases`.

- [ ] **Step 1: Write the failing tests** (each builds the function from C and calls `dependencies_of`, asserting the edge set of the body): the spec's worked example (`scanf("%d", &x); a[0] = x; b[0] = 5; y = a[0] + b[0];` with `a` and `b` declared arrays) gives edges `(0,1)`, `(1,3)`, `(2,3)` and no `(1,2)`; `int *p = &y; ...; *p = 1; z = y;` orders the two statements; a plain local never address-taken is unordered against `*p = 1`; `*q = 1; y = *r;` with both parameters is ordered; `*p = 1; y = g[0]` with `g` undeclared is ordered; `f(q); *p = 1;` is ordered for a `Pointer` parameter `q`, while `f(n); *p = 1;` with a `Scalar` `n` and `f(1); a[0] = 2;` have no edge between them (a store is not an effect).
- [ ] **Step 2: Run** `cargo test -p csearch-core subset::tests::deps` — expect the new tests to fail.
- [ ] **Step 3: Implement** the signature change, update `tests/deps.rs`'s one direct `order_of` call to pass `&MemoryFacts::of_function(function)`, and extend `expand`.
- [ ] **Step 4: Run** the same command and `cargo test -p csearch-core` — expect PASS.
- [ ] **Step 5: Commit** `git commit -am "Order statements by the places they touch"`.

### Task 7: Declarations, parameters and the named-error list

**Files:**
- Modify: `crates/csearch-core/src/translate/statements.rs` (array dimensions), `translate/items.rs` only if a parameter shape fails
- Test: `crates/csearch-core/src/codebase/tests/loading.rs`

**Interfaces:**
- Consumes: the whole pipeline (`code_base(src)` from the codebase test helpers; `cb.skipped`).
- Produces: `int a[10];`, `int a[10][10];`, `int *p;`, `int *p = &y;`, `int *p, q;` and parameters `int *p`, `int a[]`, `int a[10][10]`, `int **pp` all load, with the kind recorded by Task 3b. `int a[n];` (a dimension that is not a constant) and `int a[3] = {1,2,3};` are skipped with a named kind (`vla`, and the initialiser list's own kind); nothing else changes.

- [ ] **Step 1: Write the failing tests:** each loading form above gives `cb.skipped.is_empty()`; `int a[n];` and `int a[3] = {1,2,3};` give exactly one skipped item whose kind is non-empty; `a[i++] = 1;`, `*p++ = 1;` and `a[f()] += 1;` each skip their function with a named kind (this pins the existing desugar guards; if one of them is NOT skipped today, rule on the smallest guard and ledger it); a function using `&x`, `*p` and `a[i]` is not skipped and its statements appear in the e-graph (`search_stmts` finds `*p = 1`-shaped and `scanf`-shaped statements).
- [ ] **Step 2: Run** `cargo test -p csearch-core codebase::tests::loading` — expect the VLA test and any gaps to fail.
- [ ] **Step 3: Implement** the dimension check in `build_statement`'s `Kind::Decl` arm (walk nested `ArrayDecl` dims; a non-`Constant` dim becomes `StmtKind::Unsupported { kind: "vla" }`).
- [ ] **Step 4: Run** the same command and `cargo test -p csearch-core` — expect PASS.
- [ ] **Step 5: Commit** `git commit -am "Load array and pointer declarations, name the rest"`.

### Task 8: Patterns and search end to end

**Files:**
- Test: `crates/csearch-core/src/pattern/tests.rs`, `crates/csearch-core/src/codebase/tests/stmt_search.rs`, `crates/csearch-py/tests/test_searcher.py`
- Modify: whatever the first investigation step shows is needed (expected: nothing in `pattern/`)

**Interfaces:**
- Consumes: `compile_expr_pattern`, `compile_stmts_pattern`, `Searcher.search_stmts`, the helper `found` in `codebase/tests/expr_search.rs`.

- [ ] **Step 1: Investigate and ledger** how a pattern's order edges constrain a match: read `slotted-egraphs/src/rewrite` / `search` for the partial-order matcher and write a test in `stmt_search.rs` that searches a body where two statements commute with a pattern that lists them in the other order, once with the pattern's edge present and once absent. Record in the ledger which direction holds (a pattern with more edges than the code: match or no match). If a fragment's conservative classification would make a pattern fail where the spec says it must match, rule the smallest classification change and ledger it; skipping the dependency edges for patterns is the last resort, taken only if no classification change fixes it (Juan, 2026-12-25).
- [ ] **Step 2: Write the failing tests:** `compile_expr_pattern("*__w0")` gives `(deref (var s))`; `compile_stmts_pattern("*__w0 = 1;")` and `"scanf(\"%d\", &__w0);"` compile; `compile_expr_pattern("a[i]")` gives the same items as `"*(a + i)"` modulo slot names; core search finds `*p = 1;` in a function that has it and not in one that has `*p = 2;`; Python `search_stmts('... scanf("%d", &?x); ...')`-style (use the Python slot syntax the existing tests use) matches a source with `scanf("%d", &x);`; Python `search_stmts('... ?a[?i] = 0; ...')` matches `a[3] = 0;`; a fragment that declares its own array (`compile_stmts_pattern("int a[10]; a[0] = 1; b[0] = 2;")`) compiles and gets the same order edges as the same text in a function (`a` a region, `b` undeclared hence a pointer).
- [ ] **Step 3: Run** `cargo test -p csearch-core pattern::tests stmt_search` and, after `maturin develop` in the venv, `python -m pytest crates/csearch-py/tests/test_searcher.py -q` — expect the new tests to fail first where lowering is incomplete, then pass once Step 1's ruling is applied.
- [ ] **Step 4: Run** `cargo test --workspace` and the full pytest — expect only the known baseline failures.
- [ ] **Step 5: Commit** `git add crates docs && git commit -m "Search with *p, &x and a[i] in patterns"`.

### Task 9: Equivalence rules that ship as examples

**Files:**
- Create: `examples/rules-memory.json`
- Test: `crates/csearch-core/src/codebase/tests/saturate.rs`

**Interfaces:**
- Consumes: `RuleSpec::new(name, lhs, rhs)`, `cb.add_rules(&[RuleSpec])`, the `count` helper.

- [ ] **Step 1: Write the failing test:** with `RuleSpec::new("deref-addr", "(deref (addr ?a))", "?a")` and `RuleSpec::new("addr-deref", "(addr (deref ?a))", "?a")`, source `int f(int x) { int *p = &x; return *(&x) + 1; }`: before saturation `count(&cb, "(deref (addr ?a))")` is 1 and `count(&cb, "(add (var ?s) 1)")` is 0; after `saturate` the second count is 1 (the sum's left side became the variable). Also load `examples/rules-memory.json` through the same loader the CLI uses and assert it contains exactly these two rules.
- [ ] **Step 2: Run** `cargo test -p csearch-core saturate` — expect FAIL.
- [ ] **Step 3: Implement** the JSON file in the format of `examples/rules.json`.
- [ ] **Step 4: Run** the same command — expect PASS.
- [ ] **Step 5: Commit** `git add examples crates && git commit -m "Ship the deref-addr rules as an example"`.

### Task 10: Re-run the corpus and record the table

**Files:**
- Modify: `docs/superpowers/specs/2026-12-24-memory-model-design.md` (append `## Results`)

- [ ] **Step 1: Rebuild** the bindings (`maturin develop` in a venv under `.tmp/`) and run every spec in `corpus/` with `csearch --spec` (the loop used for G2: `corpus/*/*.yml`, `timeout 300`, one line per spec into `.tmp/corpus-after-g3.txt`).
- [ ] **Step 2: Classify** each outcome (runs with matches, runs with 0 matches, strict skip, error text) and compare with the G2 table in `2026-12-24-payload-patterns-design.md` (before: 12 strict skips, 12 zero-match runs, 3 matches, 7 errors). Name every spec that still stops and its first error.
- [ ] **Step 3: Append `## Results`** with the table and the list of remaining blockers; commit `git add -- docs/superpowers/specs/2026-12-24-memory-model-design.md && git commit -m "Record the corpus after the memory model" -- docs/superpowers/specs/2026-12-24-memory-model-design.md`.
