# Memory in the CSubset: addresses, dereferences and arrays (G3)

Status: **draft, awaiting Juan's approval** (builder check done; call-argument rule decided by Juan). Roadmap item G3 of `2026-12-23-corpus-gaps-roadmap.md`.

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

- No C types in the CAst or the ABT (`cast-does-not-model-types`): roles are decided from how a name is used.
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
- Declarations: `int a[10];`, `int *p;` and `int *p = &y;` declare the name only; the declarator's shape is dropped
  (no types). Parameters declared `int *p` or `int a[]` keep the name.
- Patterns (`compile_*_pattern`, Python) reach the same lowering, so `*p`, `&x` and `a[i]` in a pattern work with no
  extra code.

### Ordering: cells and regions

The statement summary (`subset/summary.rs`) tracks places instead of bare names. A **place** is one of:

- a **variable** `v` (as today);
- a **cell** `x`: the storage of a variable whose address is taken (`&x` anywhere in the function). Reading or writing
  `x` through its name touches the variable `x` and the cell `x` as the same thing;
- a **region** `a`: the storage behind a base `a` in `*(a + e)` or `*a`.

A base is a **region** when it is declared in this function, has no initialiser, and is never assigned. An array name
qualifies, since an array cannot be assigned. Every other base is a **pointer** and what it points to is unknown: a
parameter, a name not declared here (a global or extern), a declared name with an initialiser (`int *p = &y;`,
`char s[] = "abc"`), and a name that is assigned anywhere (`p = a`, `p = p + 1`, `p = f()`; compound assignment and
`++` desugar to plain assignment first, so they count). Cells and regions are one namespace per name: `&a` of a
region base touches region `a`.

| Statement | Reads | Writes |
|---|---|---|
| `*(a + i) = v`, `a` a region | `a`, `i`, `v` | region `a` |
| `y = *(a + i)`, `a` a region | `a`, `i`, region `a` | `y` |
| `f(&x, a)` | `x`, `a` | cell `x`, region `a`; an effect |
| `*p = v`, `p` a pointer | `p`, `v` | **every** cell and region |
| `y = *p`, `p` a pointer | `p`, every cell and region | `y` |
| a call passing a pointer `p` | `p` | every cell and region; an effect |
| `x = e` | what `e` reads | variable `x` (and the cell `x` if it is one) |

"Every cell and region" is not "every variable": a plain local that is never address-taken is untouched by a store
through a pointer. The dependency sweep (`subset/deps.rs`) expands a summary's places to edges exactly as it does
names today; the only new work is the per-function address-taken set and the assigned-base set, computed in one
syntactic pre-pass and passed to the sweep.

Limits stated up front: a callee handed no address is assumed to touch no local (false only if an earlier call stashed
an address in a global, and globals are not modelled yet); two distinct region bases are assumed not to overlap (true in
C unless a pointer joins them, and then the base is a pointer and touches everything).

### Rules settled after the builder check (the author's calls, Juan may overrule)

- **Finding the base of `*(e)`.** Flatten `e` over `+` and `-`. If exactly one leaf is a region name, the access is
  precise on that region and every other leaf is an integer offset (their reads count; a deref inside an offset is
  allowed). `*(i + a)` and `*(a + i * 2)` are therefore precise. If no leaf, or more than one, is a region name, the
  access goes through a pointer and touches everything. So `*(*(a + i) + j)` (a 2D access) has a non-name base: the
  outer deref is a pointer access. This makes 2D accesses full barriers, which is sound for both `int a[3][3]` and
  `int *a[3]` (they are indistinguishable without types); the inner `*(a + i)` stays precise. Recording the array rank
  from the declarator would recover the precision; it is a later refinement if the corpus needs it.
- **The place `Unknown`.** Memory the function cannot name (what a parameter or global pointer reaches). A pointer
  store or a call that may carry a pointer writes `Unknown` plus every cell and every region; a pointer load reads the
  same. This also covers two pointers that alias (`*p = 1; y = *q`) with no enumeration of names.
- **The universe.** The per-function pre-pass collects the address-taken names and every base name (declared or not)
  and hands them to `expand` in `subset/deps.rs`, so "every cell and region" includes names the sweep has not met yet.
- **Initialiser lists** (`int a[3] = {1,2,3};`) and **variable-length sizes** that read variables (`int a[n]`) are named
  errors. A constant size is dropped. `sizeof`, casts and `NULL` stay unsupported. `int *p, q;` already splits into
  one declaration per name. Pointer and array parameters (`int *p`, `int a[]`, `int a[10][10]`, `int **pp`) keep the
  name only.
- **Effects inside a target or index.** `a[f()] += 1` and `a[i++] += 1` stay named errors (the desugaring must not
  duplicate a call or an increment; the plan verifies how `desugar_compound_assign` guards this today). `a[i++]` and
  `*p++` stay named errors. A deref under `&&` / `||` loads; the existing rule that nothing reorders their operands
  covers it.
- **Patterns.** A fragment is classified over the fragment alone, and a base declared outside it is undeclared there,
  hence a pointer. A pattern slot used as a base is a pointer. A pattern therefore never claims more independence than
  the code around it could. The plan must verify in which direction a pattern's order edges constrain a match before
  this is final.
- **The source-rewrite rule** must give the same grouping for every `A` and `I` (`(p + 1)[0]`, `f(x)[i]`, `i[a]`,
  `a[i ? 1 : 2]`), so its template parenthesises where needed. It runs wherever the existing rules run; the plan
  verifies that the Python-path pattern fragments pass through it.
- **Call arguments** (Juan, 2026-12-24: sound for now). Without types, any variable argument that is not a region name
  may carry a pointer, so the call touches `Unknown`, every cell and every region, and is an effect. Precise
  arguments: `&x` touches cell `x`; a bare region name touches that region; `&*(e)` is the pointer `e`, classified as
  `e` is; constants and strings touch nothing. A refinement that classifies arguments by use (a name that is only ever
  an integer) can replace this later without a redesign; it is not built now.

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
