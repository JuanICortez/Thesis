//! Stage 1 tests, one file per construct family.

mod control_flow;
mod expressions;
mod items;
mod memory;
mod statements;
mod storage;
mod ternary;
mod unary;

use super::build_translation_unit;
use crate::cast::{collect_unsupported, Function, TranslationUnit};

fn lower(src: &str) -> TranslationUnit {
    build_translation_unit(src)
}

fn first_function(unit: &TranslationUnit) -> &Function {
    unit.functions().next().expect("a function definition")
}

fn reported_kinds(unit: &TranslationUnit) -> Vec<String> {
    collect_unsupported(unit)
        .iter()
        .map(|u| u.kind.clone())
        .collect()
}
