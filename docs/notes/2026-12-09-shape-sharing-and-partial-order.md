# Note: statements share an e-class by shape; why the PartialOrder matters

Written 2026-12-09 for two readers: Claude (context for the spans design) and Juan (examples
for the thesis section on the benefits of `PartialOrder`). Each claim is marked **verified**
(run in this repo), **seen** (read in the fork's code or tests, not run end to end through C
source) or **hypothesis**.

## 1. The finding

Searching `(assign ?l ?r)` with a plain pattern (`CodeBase::search_expr`) and with the
statement searcher (`CodeBase::search_statements(&["...", "(assign ?l ?r)", "..."])`) gives
different counts on the same C source. **Verified**, by a throwaway test, since reverted:

| Source (function body)         | plain `search_expr` | statement search |
|--------------------------------|:-------------------:|:----------------:|
| `c = a; d = b;` names only     | 1                   | 2                |
| `c = a; d = c;` chain          | 1                   | 2                |
| `c = a; d = 1;` var vs number  | 2                   | 2                |
| `c = a; c = a;` same statement | 1                   | 2                |

Two statements that differ only in variable names, or that repeat exactly, give **one** plain
match. A statement of a different shape (`d = 1`) gives a second one. The statement search
counts both statements in every row.

## 2. Why (hypothesis, fits all four rows)

The e-graph is *slotted*: variables are slots, and terms equal up to renaming of slots are
one e-class. `c = a` and `d = c` are both `assign(var X, var Y)` with `X != Y`, so they are
one class. `d = 1` is `assign(var, num)`, a different class.

A plain search returns one match per e-class, so it answers "does this shape exist". The
`PoSearcher` ranges over the *elements* of a `Body`; two statements are two positions in
the order even when both point at the same class, so it answers "how many places". Not yet
checked against the slotted e-graph's merging code.

Consequence for spans: a plain match is one class with a *set* of spans (`CAnalysis::merge`
unions span sets, so the data is there). A per-occurrence result must come from the
statement path or from reading that set.

## 3. What the PartialOrder buys (thesis material)

A function body is not a list and not a set: it is a **partial order** of statements, with an
edge where one must stay before another (reads, writes, effects; `subset/deps.rs`). Pattern
matching over it, as implemented in `po_match_all`:

1. **A match covers the whole body, one statement at a time.** **Verified.** A bare
   `["(assign ?l ?r)"]` matches `{ c = a; }` (1) and does not match `{ c = a; d = c; }` (0).
   `...` is the explicit "and anything else".
2. **A statement can only be taken when everything it depends on is already taken.**
   **Verified.** `[assign, "..."]` finds 1 on `c = a; d = c;`, because `d = c` reads `c`
   and cannot come first. `["...", assign, "..."]` finds both (2).
3. **Order is respected, not just presence.** **Reported** by the reviewer's probe, which I
   did not run: `["(assign ?x ?y)", "(assign ?z ?x)"]` matches `c = a; d = c;` (the second
   reads what the first wrote) and the reversed pair does not. The test in the repo uses a
   symmetric pattern, so it does not pin this (see the ledger's deferred minors).
4. **Matching is over every valid ordering.** **Seen** in `pomatch.rs` ("matches `pattern`
   against every linear extension of the partial order"). Two *independent* statements can
   be matched in either order, so a query written `x = 1; y = 2;` should find code written
   `y = 2; x = 1;`. A list encoding would miss it. Not yet run through C source.
5. **A translation unit is a discrete order.** **Seen** (Juan's decision, pinned by two tests
   in the fork, `tests/po_match/searcher.rs`): a pattern over functions matches any subset
   in any order.

Candidate thesis example: the same query on a list encoding fails twice, once on reordered
independent statements (point 4) and once on adjacency, where an unrelated statement sits
between two related ones (the `...` of point 2 and the closure the fork's `PartialOrder::new`
computes).

## 4. Reproducing the table

Add the test below to `codebase.rs` (it needs the private `code_base`, `statements`, `ASSIGN`
helpers of the test module), run it with `--nocapture`, then discard it.

```rust
#[test]
fn scratch_plain_vs_po() {
    let src = "void f(int a, int c, int d) { c = a; d = c; }";
    println!("plain={}", code_base(src).search_expr(ASSIGN).unwrap().len());
    println!("po={}", statements(src, &["...", ASSIGN, "..."]));
}
```

## 5. Open

- Confirm section 2 in the fork's merge code, or with a case that distinguishes
  "alpha-equivalent" from other explanations (e.g. `c = a; d = b;` where all four names are
  distinct is already in the table).
- Decide how spans report an occurrence: via the statement path, via the class's span set, or both.
