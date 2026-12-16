//! Stage 2: CAst → CAst, meaning-preserving for search.
//!
//! Stage 1 models C as it is written; stage 3 needs a small, regular subset.
//! This is where the gap is closed, one pass at a time, so that each rewrite
//! is separately testable and separately disableable.
//!
//! One pass per file. This module owns only the contract, the [`PASSES`] table
//! and the properties every pass must satisfy.
//!
//! **Contract, for every pass:**
//!
//! 1. *Meaning-preserving for search* — csearch is not a compiler, so a pass
//!    may approximate rare cases (it may leave a redeclared name, or turn a
//!    `do`-`while` into a `while`). No test here can check it; the pass's doc
//!    comment argues what it keeps and what it knowingly gives up.
//! 2. *Idempotent* — `p(p(x)) == p(x)`. Passes run in a fixed order but a
//!    later pass can reintroduce a shape an earlier one handled, so this is
//!    what makes the pipeline safe to re-run.
//! 3. *Never introduces `Unsupported`* — a pass may only ever narrow the set
//!    of constructs. Turning a modelled construct into an unmodelled one would
//!    lose coverage silently.
//!
//! Properties 2 and 3 are checked automatically for every entry in [`PASSES`],
//! so adding a pass to that table is what enrolls it.
//!
//! `desugar_compound_assign`, `desugar_incdec`, `for_to_while`,
//! `do_while_to_while` and `hoist_declarations` are implemented; the rest are still the identity, which satisfies both
//! properties vacuously. `flatten_blocks` is *blocked*: it needs a bare `{ .. }`
//! to be a statement, so stage 1 has to model that first, exactly as compound
//! assignment, `i++` and `for` did.

mod desugar_compound_assign;
mod desugar_incdec;
mod do_while_to_while;
mod flatten_blocks;
mod for_to_while;
mod hoist_declarations;
mod walk;

#[cfg(test)]
mod testing;

use crate::cast::TranslationUnit;

/// A stage-2 pass. By value rather than `&mut`, so a pass that restructures a
/// statement list can build a new one without fighting the borrow checker.
pub type Pass = fn(TranslationUnit) -> TranslationUnit;

/// Every pass, in the order [`normalize`] applies them, paired with a name for
/// test output.
///
/// Order matters: `flatten_blocks` runs last so it can collapse the blocks
/// `for_to_while` introduces. `do_while_to_while` neither needs nor feeds
/// `for_to_while`, but both precede `hoist_declarations`. `hoist_declarations` sits
/// between the two — after `for_to_while`, so a `for` initializer is already an
/// ordinary statement by the time it is hoisted, and before `flatten_blocks`,
/// so no inner block still declares anything when blocks are collapsed.
pub const PASSES: &[(&str, Pass)] = &[
    (
        "desugar_compound_assign",
        desugar_compound_assign::desugar_compound_assign,
    ),
    ("desugar_incdec", desugar_incdec::desugar_incdec),
    ("for_to_while", for_to_while::for_to_while),
    ("do_while_to_while", do_while_to_while::do_while_to_while),
    ("hoist_declarations", hoist_declarations::hoist_declarations),
    ("flatten_blocks", flatten_blocks::flatten_blocks),
];

/// Applies every pass in [`PASSES`], in order.
///
/// Currently the identity, since no pass is implemented.
pub fn normalize(unit: TranslationUnit) -> TranslationUnit {
    PASSES.iter().fold(unit, |unit, (_, pass)| pass(unit))
}

#[cfg(test)]
mod tests {
    use super::testing::{lower, CORPUS};
    use super::*;
    use crate::cast::{collect_unsupported, dump};
    use std::collections::HashMap;

    fn unsupported_counts(unit: &TranslationUnit) -> HashMap<String, usize> {
        let mut counts = HashMap::new();
        for found in collect_unsupported(unit) {
            *counts.entry(found.kind).or_insert(0) += 1;
        }
        counts
    }

    /// Contract 2. Compared through `dump`, which ignores spans — a pass that
    /// rebuilds a statement will not reproduce the original byte offsets.
    #[test]
    fn every_pass_is_idempotent() {
        for (name, pass) in PASSES {
            for src in CORPUS {
                let once = pass(lower(src));
                let twice = pass(once.clone());
                assert_eq!(
                    dump(&once),
                    dump(&twice),
                    "pass `{name}` is not idempotent on:\n{src}"
                );
            }
        }
    }

    /// Contract 3. A pass may narrow the set of unmodelled constructs — that
    /// is the point of desugaring — but never widen it.
    #[test]
    fn no_pass_introduces_unsupported() {
        for (name, pass) in PASSES {
            for src in CORPUS {
                let before = lower(src);
                let before_counts = unsupported_counts(&before);
                let after_counts = unsupported_counts(&pass(before));

                for (kind, after) in &after_counts {
                    let before = before_counts.get(kind).copied().unwrap_or(0);
                    assert!(
                        *after <= before,
                        "pass `{name}` introduced {} extra `{kind}` node(s) on:\n{src}",
                        after - before,
                    );
                }
            }
        }
    }

    /// The pipeline as a whole, not just each pass — running `normalize` twice
    /// must be the same as running it once, or callers have to care how many
    /// times it has been applied.
    #[test]
    fn normalize_is_idempotent() {
        for src in CORPUS {
            let once = normalize(lower(src));
            let twice = normalize(once.clone());
            assert_eq!(
                dump(&once),
                dump(&twice),
                "normalize is not idempotent on:\n{src}"
            );
        }
    }

    /// The contract tests above are only worth running against a pass that
    /// rewrites something — for an identity function they hold trivially. This
    /// replaces `no_pass_is_implemented_yet`, which asserted the opposite while
    /// that was still true of every pass: instead of pinning the vacuity, it
    /// names the passes that have escaped it.
    ///
    /// Add a pass here when it starts doing real work. If this list ever
    /// matches `PASSES` in full, the test has done its job and can go.
    #[test]
    fn the_contract_tests_are_not_vacuous() {
        const IMPLEMENTED: &[&str] = &[
            "desugar_compound_assign",
            "desugar_incdec",
            "for_to_while",
            "do_while_to_while",
            "hoist_declarations",
        ];

        for name in IMPLEMENTED {
            let (_, pass) = PASSES
                .iter()
                .find(|(pass_name, _)| pass_name == name)
                .unwrap_or_else(|| panic!("`{name}` is not in PASSES"));

            let rewrote_something = CORPUS.iter().any(|src| {
                let unit = lower(src);
                dump(&unit) != dump(&pass(unit.clone()))
            });
            assert!(
                rewrote_something,
                "`{name}` is listed as implemented but is the identity on the \
                 whole corpus — either it regressed, or CORPUS lost its input \
                 for it",
            );
        }
    }
}
