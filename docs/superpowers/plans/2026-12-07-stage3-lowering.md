# Stage-3 Lowering Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lower a normalized `Function` into a `RecExpr<CSubset>` plus a `SpanTree`, with the body as a `PartialOrder` of statement e-classes built from `dependencies_of`'s edges.

**Architecture:** Grow `CSubset` with the approved nodes. Lower expressions to nodes with names bound to slots. Lower each statement to one node, each body to `Body(MultiBind<PartialOrder>)`, taking each body's edges from the matching `Dependencies` node. Anything outside the subset returns `Err(UnsupportedError)`.

**Tech Stack:** Rust, crate `csearch-core`, the vendored fork `crates/slotted-egraphs` (`RecExpr`, `PartialOrder`, `MultiBind`, `define_language!`).

**Spec:** `crates/csearch-core/CST_TO_CAST_PLAN.md`, sections "CSubset growth" (approved 2026-12-07) and "Reaching-defs: the dependency relation".

## Global Constraints

- Run all commands from the repo root `/home/juan.cortez/Tesis/Thesis`; the package is `csearch-core`.
- Code analysis and searches use `ast-grep`, not grep.
- Docstrings say only what the function does; comments are at most 2 lines and only for non-obvious code.
- Temporary files go in a `.tmp/` folder in the session's directory, never `/tmp`.
- Commit messages end with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.
- `Num(i64)` matches `ExprKind::Int(i64)`: never narrow or widen a literal.
- `PartialOrder::new(elements, edges)` computes the transitive closure, dedups, and panics on a cycle or an out-of-range index. Pass the direct edges as they are.
- Nodes are `define_language!` variants. A node with no children is declared as a zero-field tuple variant (`Break() = "break"`), because the macro generates `Name::Variant(..)` arms.
- Not in scope: the translation-unit-level `PartialOrder` of functions; `world`; any node for `Unsupported`, `For`, `DoWhile`, `CompoundAssign`, `IncDec`.

## Review Focus

- A name reused by a nested declaration (`int f(int x) { if (x) { int x = 1; } return x; }`) is one slot: names bind flat per function.
- `if (c) { x = 1; }` and `if (c) { x = 1; } else { }` land in the same e-class (an absent `else` is an empty body).
- A call with no arguments (`g();`) lowers to a `Call` with no children, and is the statement's element with no wrapper.
- A negative literal (`return -5;`) lowers to `Num(-5)`.
- Three levels of nesting (`while` in `if` in `while`) pair each body with its own edges, with the only inner edge in the innermost body.

---

### Task 1: Grow `CSubset`

**Files:**
- Modify: `crates/csearch-core/src/lang.rs`

**Interfaces:**
- Consumes: `slotted_egraphs::{define_language, AppliedId, MultiBind, PartialOrder, Slot, ...}`.
- Produces, as `CSubset` variants (existing ones unchanged):
  - `Lt, Gt, Le, Ge, Ne (AppliedId, AppliedId)`, spelled `"lt" "gt" "le" "ge" "ne"`.
  - `Assign(AppliedId, AppliedId) = "assign"`, `Declare(AppliedId) = "declare"`.
  - `Return(AppliedId) = "return"`, `ReturnVoid() = "return_void"`, `Break() = "break"`, `Continue() = "continue"`.
  - `If(AppliedId, AppliedId, AppliedId) = "if"`, `While(AppliedId, AppliedId) = "while"`.
  - `Body(MultiBind<PartialOrder>) = "body"`.
  - `Fn(Symbol, AppliedId) = "fn"`: the function's name and its `Body` (added after Task 1, 2026-12-08; the name is identity, the slots stay in the body, so two functions with equal bodies share a child class).
  - `Call(Symbol, Vec<AppliedId>) = "call"`, `Str(Symbol) = "str"` (`Symbol` is the fork's interned `GlobalSymbol`; `String` does not implement `LanguageChildren`).

- [ ] **Step 1: Write the failing tests**

In a `#[cfg(test)] mod tests` in `lang.rs`, with a helper `placeholder() -> AppliedId` (`AppliedId::new(Id(0), SlotMap::new())`) and `occurrences(node: &CSubset) -> usize` (`node.applied_id_occurrences().len()`):
- `comparison_nodes_take_two_children`: `Lt, Gt, Le, Ge, Ne` each have 2.
- `statement_and_compound_arities`: `Assign` 2, `Declare` 1, `Return` 1, `If` 3, `While` 2.
- `leaf_statements_have_no_children`: `ReturnVoid()`, `Break()`, `Continue()` have 0.
- `call_children_are_its_arguments`: `Call(Symbol::from("g"), vec![placeholder(); 3])` has 3; `Call(Symbol::from("g"), vec![])` has 0; `Call("g", ..) != Call("h", ..)` with equal arguments.
- `body_children_are_the_orders_elements`: `Body(MultiBind { slots: vec![], elem: PartialOrder::new(vec![placeholder(); 3], vec![(0, 1)]) })` has 3.
- `leaf_statements_round_trip_through_syntax`: `RecExpr::<CSubset>::parse("(break)")`, `"(continue)"` and `"(return_void)"` parse, and printing then parsing again gives the same text. This verifies that zero-field tuple variants work in the macro.
- `const_folding_ignores_the_new_nodes`: add `Lt` over `Num(1)`, `Num(2)` to an `EGraph<CSubset, CAnalysis>` via `add_expr`; its `analysis_data(..).0` is `None`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p csearch-core lang::`
Expected: compile errors (variants missing).

- [ ] **Step 3: Add the variants to `CSubset`**

Add them to the existing `define_language!` invocation. If the macro rejects a zero-field tuple variant, rule on the smallest alternative (a constant payload such as `Break(u8)`, or extending the macro) and ledger it. Do not extend the macro for unit variants, which were judged not worth it.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p csearch-core`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add crates/csearch-core/src/lang.rs
git commit -m "Grew CSubset with statement, compound, call and comparison nodes"
```

---

### Task 2: Names, errors and expression lowering

**Files:**
- Create: `crates/csearch-core/src/subset/lower/`
- Modify: `crates/csearch-core/src/subset/mod.rs` (`pub mod lower;`)

**Interfaces:**
- Consumes: `CSubset` from Task 1; `cast::{Expression, ExprKind, BinOp, Identifier}`; `span::{Span, SpanTree}`.
- Produces:
  - `pub struct UnsupportedError { pub kind: String, pub span: Span }`, deriving `Debug, Clone, PartialEq, Eq`.
  - `pub(super) struct Names` with `fn new() -> Names`, `fn slot(&mut self, name: &Identifier) -> Slot` (a fresh slot on first use, the same slot afterwards), `fn slots(&self) -> Vec<Slot>` (in first-use order).
  - `type Lowered = (RecExpr<CSubset>, SpanTree)`.
  - `pub(super) fn lower_expression(expression: &Expression, names: &mut Names) -> Result<Lowered, UnsupportedError>`.

Mapping: `Variable` → `Var(slot)`; `Int(n)` → `Num(n)`; `String(s)` → `Str(Symbol::from(s))`; `BinaryOp` → the node of the same name (`Add Sub Mul Div Eq Lt Gt Le Ge Ne`) with the two operands as children; `Call` → `Call(Symbol::from(callee name), placeholders)` with one child per argument, in order; `Unsupported { kind }` → `Err` carrying that kind and the expression's span. A node's `SpanTree` is `SpanTree::node(span, child trees)` in child order; a leaf is `SpanTree::leaf(span)`. Children in a `RecExpr` replace the node's `AppliedId` placeholders in order.

- [ ] **Step 1: Write the failing tests**

In `lower.rs`'s test module, with a helper `expression(src: &str) -> Expression` that lowers `int f(int x, int y) { return <src>; }` with `crate::translate::build_translation_unit` and returns the `Return`'s expression:
- `the_same_name_is_one_slot_and_different_names_differ`: lowering `x + x` gives two `Var` children with equal slots; `x + y` gives different ones.
- `a_binary_op_has_its_operands_as_children`: `x + 1` is `Add` with children `[Var, Num(1)]`.
- `every_operator_maps_to_its_node`: `x + y`, `-`, `*`, `/`, `==`, `<`, `>`, `<=`, `>=`, `!=` map to `Add Sub Mul Div Eq Lt Gt Le Ge Ne` (use `matches!`).
- `a_call_keeps_its_callee_and_argument_order`: `g(x, 1)` is `Call(g, _)` with children `[Var, Num(1)]`.
- `a_string_literal_is_a_str_node`: `"hi"` lowers to `Str(Symbol::from(..))` of the payload stage 1 stores (check whether it includes the quotes).
- `an_unsupported_expression_is_an_error_with_its_kind_and_span`: `x ? 1 : 0` returns `Err` whose `span` equals the expression's span and whose `kind` is non-empty.
- `the_span_tree_mirrors_the_expression`: for `g(x + 1, y)`, the `SpanTree` and the `RecExpr` have the same child count at every node, and the root span is the expression's.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p csearch-core subset::lower`
Expected: compile errors (nothing defined).

- [ ] **Step 3: Implement `UnsupportedError`, `Names`, `lower_expression`**

A node's `AppliedId` placeholders are `AppliedId::new(Id(0), SlotMap::new())`; build each node with the right number of placeholders and put the lowered operands in `RecExpr::children`. Lowering an operand's error returns it unchanged.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p csearch-core subset::lower`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/csearch-core/src/subset
git commit -m "Added expression lowering into CSubset"
```

---

### Task 3: Statements, bodies and `lower_function`

**Files:**
- Modify: `crates/csearch-core/src/subset/lower/`
- Modify: `crates/csearch-core/src/subset/mod.rs` (`pub use lower::{lower_function, UnsupportedError};`)

**Interfaces:**
- Consumes: Task 2's items; `subset::deps::{dependencies_of, Dependencies}` (its `order.edges` and `children[i][k]`); `PartialOrder::new`; `cast::{Function, Compound, Statement, StmtKind}`.
- Produces: `pub fn lower_function(function: &Function) -> Result<(RecExpr<CSubset>, SpanTree), UnsupportedError>`.

Behavior:
- `Names` starts with the parameters, in order, so they come first; other names are added in first-use order.
- The function is `Fn(Symbol::from(name), body)` whose only child is `Body(MultiBind { slots: names.slots(), elem: PartialOrder::new(placeholders, edges) })`, whose children are the lowered statements, built after the whole body is lowered. A nested body is the same `Body` variant with `slots` empty.
- A body's `edges` are `Dependencies.order.edges` for that body. The nested bodies of statement `i` are `children[i]` in order: an `If`'s `then` and, if present, its `else`; a `While`'s body. An absent `else` lowers to an empty `Body` with no edges, without consuming a `children` entry.
- Statements: `Declaration { value: Some(v) }` → `Assign(Var(name), v)`; `Declaration { value: None }` → `Declare(Var(name))`; `Assign` → `Assign(lhs, rhs)`; `ExprStmt(e)` → the lowered `e` itself; `Return(Some(e))` → `Return(e)`; `Return(None)` → `ReturnVoid()`; `Break`, `Continue` → leaves; `If` → `If(cond, then, else)`; `While` → `While(cond, body)`.
- Anything else is an `Err` with the statement's span: `Unsupported { kind }` keeps its `kind`; a leftover `CompoundAssign`, `IncDec`, `DoWhile` or `For` uses the kinds `"compound_assign"`, `"incdec"`, `"do_while"`, `"for"`. The first error in statement order wins.
- `SpanTree`: the `Fn`'s span is the function's span; a `Body`'s span is its compound's span (the function body's for the one under `Fn`); every other node's is its statement's; children follow the `RecExpr` child order.

- [ ] **Step 1: Write the failing tests**

With a helper `lowered(src: &str) -> Result<(RecExpr<CSubset>, SpanTree), UnsupportedError>` that runs `build_translation_unit`, `crate::normalize::normalize`, and `lower_function` on the first function:
- `the_order_holds_the_closure_of_the_direct_edges`: `int f(int x, int y) { x = 1; y = x; x = 2; return y; }` — the root is an `Fn` whose child is a `Body` whose `elem.order`, as `(before, after)` pairs, is `{(0,1),(0,2),(0,3),(1,2),(1,3)}`.
- `renamed_functions_are_the_same_class`: `int f(int a) { a = a + 1; return a; }` and `int g(int b) { b = b + 1; return b; }`, added to one `EGraph<CSubset, CAnalysis>` with `add_expr`: the roots differ (the names are identity) and the `Body` children satisfy `eg.eq`. Add `same_name_and_equal_bodies_are_the_same_function`: two lowerings of `f` are `eg.eq` at the root.
- `different_bodies_are_different_classes`: `a + 1` against `a - 1` do not.
- `every_name_is_bound_once`: for `int f(int x, int y) { int t = x; y = t; return y; }`, the `Fn`'s `Body` has 3 slots, parameters first.
- `a_declaration_with_a_value_is_an_assign_and_without_is_declare`: the first element of `int f(int x) { int y = 1; return y; }` is `Assign`; of `int f(int x) { int y; y = 1; return y; }` is `Declare`.
- `an_expression_statement_is_its_expression`: the first element of `int f(int x) { g(x); return 0; }` is a `Call` node.
- `an_if_without_else_has_an_empty_else_body`: the third child of the `If` is a `Body` with 0 elements.
- `a_while_body_uses_its_own_edges`: `int f(int n, int y) { while (n) { y = n; n = 0; } return y; }` — the loop's body order is `{(0,1)}`.
- `unsupported_and_unnormalized_constructs_are_errors`: `goto end;` returns an `Err` whose `span` is that statement's; lowering a `for` that normalization did not touch (call `lower_function` directly on `build_translation_unit` output) returns `Err` with kind `"for"`.
- `the_span_tree_mirrors_the_whole_function`: at every node the `SpanTree` and `RecExpr` child counts agree, and the root span is the function's, its `Body`'s the function body's.
- `an_empty_function_has_an_empty_body`: `int f(void) { }` → an `Fn` over a `Body` with 0 elements and no order.
- Review Focus tests: `a_nested_declaration_of_a_parameters_name_is_one_slot` (`int f(int x) { if (x) { int x = 1; } return x; }` → 1 slot); `an_absent_else_equals_an_empty_else` (two functions, `eg.eq` on their `Body` children); `a_call_with_no_arguments_has_no_children` (`g();` element is `Call("g", _)` with 0 children); `a_negative_literal_is_a_negative_num` (`return -5;` → a `Num(-5)` child of `Return`); `nested_bodies_get_their_own_edges` (`int f(int n, int a, int b) { while (n) { if (n) { while (n) { a = b; b = 1; } } } return a; }` — only the innermost body has an edge, `(0,1)`).

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p csearch-core subset::lower`
Expected: compile errors (`lower_function` missing).

- [ ] **Step 3: Implement `lower_function` and the statement and body lowering**

Lower the body's statements first, collecting errors in order, then build the `PartialOrder` with the matching edges. Walk the `Dependencies` tree alongside the statements so nested bodies get their own `children` entries; keep that walk in one function so the index alignment lives in one place.

- [ ] **Step 4: Run the whole suite**

Run: `cargo test -p csearch-core`
Expected: all pass.

- [ ] **Step 5: Update the plan doc**

In `CST_TO_CAST_PLAN.md`, mark "CSubset growth" and the lowering as implemented 2026-12-07 with a pointer to `lang.rs` and `subset/lower/`, and note that the translation-unit-level `PartialOrder` is next.

- [ ] **Step 6: Commit**

```bash
git add crates/csearch-core
git commit -m "Added stage-3 lowering of a function into a PartialOrder body"
```
