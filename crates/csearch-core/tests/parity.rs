//! The rewrite rules alone, with no Rust normalize pass, must reproduce the golden dumps.
use csearch_core::cast::dump;
use csearch_core::fold::fold_constants;
use csearch_core::source_rewrite::rewrite_source;
use csearch_core::translate::build_translation_unit;

mod common;
use common::{cases, expected_sections};

/// Cases the rules alone do not reproduce yet. Each must still differ, so the list cannot go stale.
const KNOWN_GAPS: &[&str] = &[
    "for_to_while-03",
    "for_to_while-05",
    "for_to_while-09",
    "for_to_while-11",
    "for_to_while-12",
    "for_to_while-13",
    "for_to_while-14",
    "for_to_while-17",
    "for_to_while-spike-11",
    "for_to_while-spike-12",
    "for_to_while-spike-13",
    "for_to_while-spike-14",
    "hoist_incdec-spike-16",
];

fn rules_only(src: &str) -> String {
    format!("{}\n", dump(&fold_constants(build_translation_unit(&rewrite_source(src).text))))
}

#[test]
fn rules_alone_reproduce_the_golden_set() {
    let expected = expected_sections();
    let mut wrong = Vec::new();
    for (name, src) in cases() {
        let matches = rules_only(&src) == expected[&name];
        if matches == KNOWN_GAPS.contains(&name.as_str()) {
            wrong.push(format!("{name} ({})", if matches { "listed as a gap but matches" } else { "differs" }));
        }
    }
    assert!(wrong.is_empty(), "{} cases:\n{}", wrong.len(), wrong.join("\n"));
}
