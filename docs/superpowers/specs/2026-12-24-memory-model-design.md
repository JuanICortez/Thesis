# Memory in the CSubset: addresses, dereferences and arrays (G3)

Status: **approved 2026-12-24, amended 2026-12-25** (storage kinds, decision 4; patterns keep the default). Roadmap item G3 of `2026-12-23-corpus-gaps-roadmap.md`.

## Intent

Real C reads and writes memory: `scanf("%d", &x)`, `*p`, `a[i] = i + 1`. Today every one of these is an unsupported
`UnaryOp` or `ArrayRef`, and one of them skips the whole function, so nothing inside it can match. G3 makes them
ordinary expressions of the e-graph, so rewrite rules can work inside them (`*(&x)` to `x`, an index expression
rewritten like any other), and makes statement ordering sound in their presence. It is the biggest single lever on the
corpus: most of the 12 specs that a strict skip stops, and the remaining `UnaryOp` and `ArrayRef` pattern errors.

## Decisions (Juan, 2026-12-24)

1. Memory is made of **ordinary expression nodes**, not opaque statements, so rewrites apply to any expression.
2. Arrays are written as pointer arithmetic: `a[i]` becomes `*(a + i)` by a **source-rewrite rule**; there is no index
   node. `a[i][j]` becomes `*(*(a + i) + j)`.
3. Ordering precision is **option 2, regions by base name** (below), not "everything" and not a points-to analysis.
4. (2026-12-25) Each name has a **storage kind** read from its declarator, kept in a per-function table. It replaces the
   "never assigned" heuristic for regions, makes call arguments exact, and gives arrays a rank. Expressions stay
   kind-free; patterns change nothing (see "Storage kinds").
5. (2026-12-25) Dependencies are decided from the function body alone: **two pointer parameters are taken not to alias
   each other**, whatever a caller passes. An array parameter is a pointer, as in C.

## Goals, non-goals, anti-goals

Goals: `&e`, `*e` (as a value and as an assignment target), arrays through `*(a + i)`, pointer-typed declarations and
parameters load; patterns written in C (`*p`, `&x`, `a[i]`) compile to the same nodes; statement dependencies stay
sound; a function holding them is no longer skipped.

Non-goals: types, `sizeof`, scaled pointer arithmetic (`+` on a pointer is an offset in elements), structs and member
access, global variables (modelled later), `goto`, function pointers, pointer-to-pointer analysis, `-x` / `!x` / `~x`
(G4), character constants (G4).

Anti-goals: a half model that a real one would replace; silently treating an unmodelled construct as harmless (an
unsupported construct stays an explicit, named error).

## Constraints

- No C types in the CAst or the ABT (`cast-does-not-model-types`): expressions carry no type. A name's storage kind
  (scalar, pointer, array rank) is a role in a per-function side table, not a type of any expression.
- No fixpoint, no CFG, no SSA (`abt-dag-encoding`): the summary stays one syntactic pass per statement.
- `&&` / `||` operand order stays unmodelled; no rule may reorder their operands (unchanged).
- Everything unsupported remains a loud error (`loud-skips`).

## Approaches

For the ordering precision (what a store or call is taken to touch):

1. **Conservative.** Any store through a deref, and any call given an address or pointer, reads and writes everything.
   Smallest and sound, but `x = 1; a[i] = 2;` stay ordered, which hides equivalences. Rejected.
2. **Regions by base name (chosen).** Cells and regions, below.
3. **Real points-to analysis.** Precise but needs a fixpoint and heavy machinery. Rejected.

For arrays: an index node (`a[i]`) was rejected in favour of pointer arithmetic by source rewrite: one node fewer, and
the existing arithmetic rules apply inside the offset.

## Design

### Nodes and lowering

- CAst: `ExprKind::AddrOf(Box<Expression>)` and `ExprKind::Deref(Box<Expression>)`. An assignment target may be a
  `Variable` or a `Deref`. `&e` is only accepted when `e` is a variable or a `Deref` (`&*p`, `&x`); `&a[i]` has become
  `&*(a + i)` by then.
- ABT (`lang.rs`): `Addr(AppliedId) = "addr"` and `Deref(AppliedId) = "deref"`. `Assign(lhs, rhs)` is unchanged: its
  left child is already an expression e-class.
- Source rewrite: one rule, `$A[$I]` to `*($A + $I)`, in the phase that runs to a fixed point so nested indexing
  rewrites fully. Spans map back to the original text as for the existing rules.
- Declarations: `int a[10];`, `int *p;` and `int *p = &y;` declare the name; the declarator is reduced to a storage
  kind (next section) and the rest of its shape is dropped. Parameters declared `int *p` or `int a[]` do the same.
- Patterns (`compile_*_pattern`, Python) reach the same lowering, so `*p`, `&x` and `a[i]` in a pattern work with no
  extra code.

### Storage kinds

`Function` gains `storage: HashMap<Identifier, Storage>`, filled by `translate/` from the declarators of the parameters
and of every declaration in the body. `Storage` is `Scalar`, `Pointer` or `Array(rank)`, read from the outermost node of
treecparser's declarator: `TypeDecl` is `Scalar`, `PtrDecl` is `Pointer` (so `int (*p)[3]` and `int **pp` too),
and a chain of `ArrayDecl` is `Array(n)` with `n` the number of consecutive `ArrayDecl` (so `int a[]` and `int a[10]` are
`Array(1)`, `int m[3][3]` is `Array(2)`, and `int *a[3]` is `PointerArray(1)`, an array whose elements are pointers;
a `PointerArray` is a region for access purposes). A name
absent from the table (a global, an extern, a typedef'd type, a pattern slot) has **unknown** storage and is treated as
a pointer, the sound default. A name declared twice with different kinds is recorded as `Pointer`.

Only the summary (`subset/summary.rs`) and the sweep read the table. It never reaches an expression, a rewrite rule
or an e-class. A parameter or local of a shape the reduction cannot represent (a function pointer, a struct) stays
an unsupported construct, as today.

### Ordering: cells and regions

The statement summary (`subset/summary.rs`) tracks places instead of bare names. A **place** is one of:

- a **variable** `v` (as today);
- a **cell** `x`: the storage of a variable whose address is taken (`&x` anywhere in the function). Reading or writing
  `x` through its name touches the variable `x` and the cell `x` as the same thing;
- a **region** `a`: the storage behind a base `a` in `*(a + e)` or `*a`.

A base is a **region** when its storage is `Array(n)` or `PointerArray(n)` (a local array; the language does not let
an array name be assigned), or when it is a **stable pointer**: a parameter of `Pointer` storage that the function
never assigns, never redeclares and never takes the address of (`int *p`, and `int a[]`, which is the same
parameter). A stable pointer is one region of rank 1, named `*p`: what it points to is its own memory, apart from
every other parameter's and every local's. Every other base is a **pointer** and what it points to is unknown: a
local pointer, a parameter the function assigns (`p = p + 1`, `p = a`), a `Scalar` used as an address, and a name with
no table entry (a global). Cells and regions are one namespace per name: `&a` of a region base touches region `a`. A declaration of an array with a string initialiser (`char s[] = "abc"`) also writes its
region.

| Statement | Reads | Writes |
|---|---|---|
| `*(a + i) = v`, `a` a region | `a`, `i`, `v` | region `a` |
| `y = *(a + i)`, `a` a region | `a`, `i`, region `a` | `y` |
| `f(&x, a)` | `x`, `a` | cell `x`, region `a`; an effect |
| `*p = v`, `p` a stable pointer | `p`, `v` | region `*p` |
| `y = *p`, `p` a stable pointer | `p`, region `*p` | `y` |
| `*p = v`, `p` any other pointer | `p`, `v` | **every** cell and region |
| `y = *p`, `p` any other pointer | `p`, every cell and region | `y` |
| a call passing a stable pointer `p` | `p`, region `*p` | region `*p`; an effect |
| a call passing any other pointer `p` | `p` | every cell and region; an effect |
| `x = e` | what `e` reads | variable `x` (and the cell `x` if it is one) |

"Every cell and region" is not "every variable": a plain local that is never address-taken is untouched by a store
through a pointer. The dependency sweep (`subset/deps.rs`) expands a summary's places to edges exactly as it does
names today; the only new work is the per-function address-taken set and the assigned-base set, computed in one
syntactic pre-pass and passed to the sweep.

Limits stated up front: a callee handed no address is assumed to touch no local (false only if an earlier call stashed
an address in a global, and globals are not modelled yet); two distinct region bases are assumed not to overlap (true in
C unless a pointer joins them, and then the base is a pointer and touches everything).

### Rules settled after the builder check (the author's calls, Juan may overrule)

- **Finding the base of `*(e)`.** Flatten `e` over `+` and `-`. A leaf is an *address into region `a` at level k* when it
  is the region name `a` (level 0), or a `Deref` whose operand is an address into `a` at level k-1, provided k is below
  `a`'s rank. If exactly one leaf is such an address, the access is precise on region `a` and every other leaf is an
  integer offset (their reads count; a deref inside an offset is allowed). `*(i + a)` and `*(a + i * 2)` are precise.
  If no leaf, or more than one, is an address into a region, the access goes through a pointer and touches
  everything. With the rank, `a[i][j]` on `int m[3][3]` (rank 2) is precise on `m`, while on `int *a[3]` (rank 1) the
  inner `*(a + i)` is an element, a pointer value, so the outer deref is a pointer access.
- **The place `Unknown`.** Memory the function cannot name (what a parameter or global pointer reaches). A pointer
  store or a call that may carry a pointer writes `Unknown` plus every cell and every region; a pointer load reads the
  same. This also covers two pointers that alias (`*p = 1; y = *q`) with no enumeration of names.
- **The universe.** The per-function pre-pass collects the address-taken names and every base name (declared or not)
  and hands them to `expand` in `subset/deps.rs`, so "every cell and region" includes names the sweep has not met yet.
- **Initialiser lists** (`int a[3] = {1,2,3};`) and **variable-length sizes** that read variables (`int a[n]`) are named
  errors. A constant size is dropped (the rank is kept). `sizeof`, casts and `NULL` stay unsupported. `int *p, q;`
  already splits into one declaration per name, each with its own kind (`p` is `Pointer`, `q` is `Scalar`). Pointer and
  array parameters (`int *p`, `int a[]`, `int a[10][10]`, `int **pp`) are recorded in the table.
- **Effects inside a target or index.** `a[f()] += 1` and `a[i++] += 1` stay named errors (the desugaring must not
  duplicate a call or an increment; the plan verifies how `desugar_compound_assign` guards this today). `a[i++]` and
  `*p++` stay named errors. A deref under `&&` / `||` loads; the existing rule that nothing reorders their operands
  covers it.
- **Patterns** (Juan, 2026-12-25). A fragment is wrapped in a function and goes through the same translate and lower
  path as real code, so its table comes from the declarations the fragment itself contains (`int a[10]; a[i] = 0;`
  works exactly as in code). A name the fragment does not declare has unknown storage and is a pointer: treecparser's
  output for `*q` or `q[i]` shows only the use, which cannot tell an array from a pointer, so nothing is inferred from
  use. Patterns need no precision, and the dependency calculation is NOT made optional for them. The plan verifies in
  which direction a pattern's extra order edges constrain a match; if they block matches the code allows, the order
  of remedies is: a smaller classification change for fragments, and only as a last resort skipping the dependency
  edges for patterns.
- **The source-rewrite rule** must give the same grouping for every `A` and `I` (`(p + 1)[0]`, `f(x)[i]`, `i[a]`,
  `a[i ? 1 : 2]`), so its template parenthesises where needed. It runs wherever the existing rules run; the plan
  verifies that the Python-path pattern fragments pass through it.
- **Call arguments** (Juan, 2026-12-24: sound; refined 2026-12-25 by the storage kinds). A variable argument whose
  storage is `Scalar` touches nothing. A stable pointer touches its own region `*p`. Any other `Pointer` variable, or a name with no table entry, may
  carry a pointer, so the call touches `Unknown`, every cell and every region, and is an effect. Also precise: `&x` touches cell `x`; an
  `Array` name touches that region, and a `PointerArray` name touches that region and every pointee (the callee may
follow a stored pointer); `&*(e)` is the pointer `e`, classified as `e` is; constants and strings touch
  nothing.

### Equivalences

The new nodes get their identities as user rewrite rules (`equivalences-are-user-rewrite-rules`), not stage-2 passes:
`*(&x)` to `x` and `&*p` to `p` are candidates, shipped as examples, not built in. Offsets use the existing `add`
rules.

## Tests (shape, to be detailed in the plan)

Lowering: each construct lowers and prints back; an unsupported form (`&5`, `&(a + b)`) is a named error. Summary: one
test per table row, including two arrays that commute and a pointer store that orders against both. Dependencies: the
worked example (scanf, two array stores, a read) gives exactly the expected edges. Source rewrite: `a[i]`, `a[i][j]`
and `a[b[i]]` rewrite and map back. Search: patterns with `*p`, `&x`, `a[i]` match. Corpus re-run with the table in a
Results section, as for G2.

## Left to the builder

Where the address-taken and assigned-base sets live (a small struct passed to the sweep), the exact place type
(`Place` enum versus encoded names), and error wording.

## Results

Measured 2026-12-25 by running the 34 specs of `corpus/` with `csearch --spec` on the `memory-model` branch (Task 9
commit `4150a40`), against the same loop run after G2 (`2026-12-24-payload-patterns-design.md`). Nothing else changed.

| First outcome | After G2 | After G3 |
|---|---|---|
| Strict skip stops the run (`allow-skipped` needed) | 12 | **4** |
| Runs, 0 matches | 12 | 19 |
| Runs, matches | 3 | 7 |
| Error, pattern fragment `ArrayRef` | 3 | **0** |
| Error, pattern fragment `UnaryOp` | 2 | 2 |
| Error, pattern fragment `Constant` (char constant) | 2 | 2 |

The 11 that moved:

- `op_mult_example02`, `op_sum_example02`, `op_sum_example03`, `op_sum_example04` (strict skip to matches): the
  compound assignments and increments on the target now desugar and load, so the plain pattern finds them.
- `op_mult_example03`, `read_example02`, `read_example03`, `if_example02` (strict skip to 0 matches): they load and
  search; the target holds an equivalent form (a rule or a pass, roadmap G6), not a gap in the model.
- `two_fors_example02`, `example02` and `exchange_if_for_example02` of `eqClass05` (pattern `ArrayRef` error to 0
  matches): the index in the pattern is accepted; the target holds the other form.

Remaining blockers, by first error: `simple_example02` and `simple_example02_wrong_values` stop on a unary minus
(`UnaryOp`, G4); `assign_example02` on a `TernaryOp`; `assign_example03` on a `Switch`. The two `UnaryOp` pattern
errors (`associative`, `DeMorgan`) are `!` / `-` in the pattern (G4) and the two `Constant` errors are character
constants (G4).

Two things G3 added beyond the plan, both needed for the corpus to load: the compound-assignment and increment
rewrite rules now accept a memory target without side effects (`a[i] += 1`, `*p += 1`, `a[i]++`), and a pattern's own
order edges were found not to reach the search at all (a nested body pattern matches only a code body with no edges
between its statements), which is a limit of compound patterns and not of this model.

Reproduce: `.tmp/run-corpus-g3.sh $PWD/.tmp/corpus-after-g3.txt` (not committed; the script loops `csearch --spec` over
`corpus/*/*.yml` and needs an absolute output path).

## Known limits (from the final review, 2026-12-25)

- Two pointer parameters are assumed not to alias (Juan, 2026-12-25): `f(int *a, int *b) { *a = 1; *b = 2; }` has no
  edge, although a caller may pass the same memory twice. Revisit only if enough corpus examples need it.
- A nested `(body ...)` pattern matches only a code body with no edge between its statements. G3 gives memory
  statements more edges (every pointer store), so compound patterns over pointer code rarely match; the next
  compound-pattern item (an order-free branch) is the remedy.
- The index rewrite `*(($A) + ($I))` is not parenthesised as a whole, so `p[0]++`, `a[i].x` and `fp[i](1)` regroup
  as `*(…++)`, `*(…).x`, `*(…)(1)`. Every one of those forms is unsupported anyway, so the error stays loud with
  the wrong node kind. Wrapping the template as `(*(($A) + ($I)))` would fix it.
- Integer typedefs (`size_t`, `uint8_t`) are recorded as `Pointer`, and a dimension that is a constant name
  (`int a[N]`) is reported as `vla`.
