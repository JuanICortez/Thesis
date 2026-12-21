# Redundancy matching bug (slotted-egraphs, inherited from upstream)

This note covers two separate upstream failures that both involve redundant slots:
the matching bug below, and `shrink_with_symmetry` (see the last section).

Status: **open upstream, not fixed in our fork.** Found while syncing the fork with
`memoryleak47/slotted-egraphs` on 2026-12-17 (upstream head `48cefee`).

## Symptom

A rewrite rule does not fire even though its left-hand side matches the term exactly.
Nothing is rewritten wrongly: matches are **missed**, so a search or saturation returns
less than it should and no error is raised.

## Cause

`ematch` keeps one e-graph-slot to pattern-slot bijection for the whole match
(`partial_slotmap`, `src/rewrite/ematch.rs`, filled in `ematch_node`). It fails in two cases:

1. **Same slot under independent binders.** A pattern such as
   `(app (lam $x (var $x)) (lam $x (var $x)))` is renamed during matching to
   `(app (lam $x1 ...) (lam $x2 ...))`. Two distinct e-graph slots then have to map to the
   single pattern slot `$x`, and the bijection refuses.
2. **Redundant slots.** A class can carry a *redundant* slot (one that exists in some
   readings and vanishes in others, e.g. `zero` after `zero => (sub (var $x) (var $x))`).
   A pattern repeating a variable (`(sub ?x ?x)` inside `f`) needs that slot identified
   with another slot, and `ematch` cannot branch on that choice.

`multi_ematch` (`src/rewrite/multipat.rs`) does not have the problem: it branches on slot
equalities through `union_slot` / `final_refine`. A real fix is probably routing plain
`ematch` through the same machinery.

## Reproductions

Three tests, all failing identically on pristine `upstream/main`:

| Test | File | Shape |
|---|---|---|
| `lambda::redundancy_matching_bug` | `tests/lambda/mod.rs` | case 1, repeated `$x` under two `lam` |
| `arith2::redundancy_matching_bug2` | `tests/arith2/mod.rs` | case 2, `(f (sub ?x ?x) (sub ?x ?x))` over redundant `zero` |
| `arith2::redundancy_matching_bug3` | `tests/arith2/mod.rs` | case 2, redundant slot must alias a non-redundant one |

Case 1 has a workaround: use distinct slot names in the pattern
(`(lam $x ...) (lam $x2 ...)` makes the lambda test pass).

## History upstream

- `5211cb9` "ematch: let a pattern's bound slots be identified" fixed case 1 only.
- `d36e0ba` reverted it: "does not provide a general solution to the redundancy matching."
- `98f2220` added a failing multipat test; `27d937b` fixed that one for `multi_ematch`.

## What we did about it

- CI in the fork skips these tests: `.github/workflows/rust.yml` runs
  `cargo test ... -- --skip redundancy_matching_bug`. **Remove the skip once upstream
  fixes the bug**, so the tests guard the fix.
- `shrink_with_symmetry` is skipped only in the two `explanations` CI steps.
- Nothing else is patched.

## Does it touch csearch?

Probably rarely. `CSubset` has one slot node, `Var(Slot)`, as a leaf; the only binder-like
node is `Body(MultiBind<PartialOrder>)`, matched through our `PoSearcher` / `PoMatch` path.
Rules go through `ematch_all_with_roots` and `Rewrite::from_parts`.

Where it could bite: a rule whose left-hand side repeats a variable, such as `(eq ?a ?a)`,
applied to classes that gained a redundant slot after a rule dropped a variable
(for example `x * 0 => 0`).

## If a rule seems to miss matches

1. Check that the rule repeats a variable or a slot on its left-hand side.
2. Reduce it to a minimal term and rule, and compare with the three tests above.
3. Try the same left-hand side as a `MultiPattern`: one `?v == (node ?child ...)`
   equation per e-node, with a repeated variable for the repeated slot (see
   `multipat_test` in `tests/arith2/mod.rs`). If `multi_ematch` finds the match and
   `ematch` does not, it is this bug.
4. Check upstream for a fix before patching `ematch.rs` ourselves.

## Second failure: `shrink_with_symmetry` (explanations only)

Not a matching bug, but a neighbour: it is about redundant slots being shrunk away.
Cause not traced; only observed.

- Test: `fgh::shrink_with_symmetry` in `tests/fgh/mod.rs`, added upstream as "bug found by
  oflatt-claude". It equates `(f $0 $1)` with `(f $1 $0)` and with `(g $1 $1)`, then
  expects the single class to end with 0 slots. The test's comment records that its
  author disagrees with the reviewer on whether the right answer is 0 or 1.
- Passes with no features and with `--features checks`.
- Fails with `--features explanations` and `--features checks,explanations`, also on
  pristine `upstream/main`. The panic is an internal consistency check, not the test's
  own assertion:

| Features | Where | Message |
|---|---|---|
| `explanations` | `src/egraph/check.rs:97` | class slots `{}` vs proof permutation keys `{$f2}` |
| `checks,explanations` | `src/egraph/rebuild.rs:38` | element `id0[]` vs proof `id0[$f1 -> $f1]` |

In both, the class dropped a slot as redundant while the recorded proof still mentions it.
Proofs are only built under `explanations`, which is why the plain build does not notice.

Impact for csearch: none known. `csearch-core` depends on the fork with default features
(`slotted-egraphs = { path = "../slotted-egraphs" }`), so `explanations` is off. If we ever
enable it, expect this panic on classes that shrink slots.
