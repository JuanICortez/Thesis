# Range-merge rules for `assign_example03`

Branch `range-merge-rules` (from `switch-peeling`, which has an open PR; rebase onto `main` once it merges).

**Goal:** the switch rewrite turns `assign_example03` into `if (x == 0 || ... || x == 5) { y = y - x; } else { y = y + x; }`. The pattern is `if (x > 5) { y = y + x; } else { y = y - x; }`. User rules bridge the two, assuming `x >= 0` (Juan, 2026-12-31).

## Rules (lhs is the source form, rhs the pattern form)

1. `singleton`: `(eq ?x ?a)` -> `(and (ge ?x ?a) (le ?x ?a))`. Always sound.
2. `union-ascending`: `(or (and (ge ?x ?a) (le ?x ?b)) (and (ge ?x ?c) (le ?x ?d)))` -> `(and (ge ?x ?a) (le ?x ?d))`, `when: successor(b, c)`. Always sound.
3. `union-descending`: the same with `when: successor(d, a)`. Needed because `||` operands are never reordered.
4. `assume-nonneg-range`: `(if (and (ge ?x 0) (le ?x ?n)) ?t ?e)` -> `(if (gt ?x ?n) ?e ?t)`. The only unsound rule: it trusts `x >= 0`. Keep it a separate, named rule.

## Steps

- [x] 1. **Juan:** implement `is_successor` in `crates/csearch-core/src/rewrite/conditions.rs` (the `TODO(human)`; watch `i64::MAX` overflow). `cargo test -p csearch-core successor_condition` goes green. Already in place: `two_variables`, the `"successor"` arm, the red test in `codebase/tests/saturate.rs`.
- [x] 2. Compile-check the four rule sides (the guide §4 snippet). `eq`, `or`, `le`, `ge`, `gt` exist in `lang.rs`.
- [x] 3. Saturate tests, one per rule: singleton fires; union merges 1,2 and 2,3 in a chain; a gap (0, 2) does not merge; descending chain merges only with rule 3; rule 4 turns the merged range into `gt` with swapped branches.
- [x] 4. Put the rules in a rules file and wire it into `corpus/eqClass08/assign__assign_example03.yml` (how a spec loads rules: guide §2). Expect 1 match.
- [x] 5. Negative check (guide §6): a chain with a gap, e.g. `case 0: case 2:`, against the same pattern gives 0 matches.
- [x] 6. Full corpus run against `.tmp/corpus-switch.txt` (the `switch-peeling` baseline). Watch the other 33 specs for changed counts and for run time, since rule 1 adds a sibling to every `==`. Search for `has overflowed|SIGABRT`.
- [x] 7. Docs: a guide §5/§6 line recording the `x >= 0` assumption and rule 4 as a domain rule; mention that `when` conditions are `const`, `nonzero`, `successor`. Consider a short ADR for "domain assumptions live in named rules".
- [ ] 8. Open the PR (Juan decides when).

## Known limits

- A chain in non-consecutive order (`case 0, 2, 1`) does not merge.
- Rule 4 only applies to a lower bound of exactly `0`.
- `x` is read once per equality in the source; harmless for pure comparisons (ADR 0005 notes the `volatile` caveat).
