//! Shared test fixtures for stage 2.
//!
//! Lives here rather than in each pass's own test module so that a pass tests
//! itself against the same inputs the contract properties use.

use std::collections::HashMap;

use crate::cast::{collect_unsupported, TranslationUnit};
use crate::translate::build_translation_unit;

pub fn lower(src: &str) -> TranslationUnit {
    build_translation_unit(src)
}

/// How many `Unsupported` nodes of each kind the tree holds.
pub(crate) fn unsupported_counts(unit: &TranslationUnit) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for found in collect_unsupported(unit) {
        *counts.entry(found.kind).or_insert(0) += 1;
    }
    counts
}

pub use crate::testing::CORPUS;
