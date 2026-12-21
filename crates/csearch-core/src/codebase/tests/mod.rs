use super::{CodeBase, SearchError};
use crate::translate::build_translation_unit;
use crate::analysis::CAnalysis;
use crate::fold::fold_constants;
use crate::normalize::normalize;
use crate::span::Span;
use crate::subset::lower_translation_unit;

mod loading;

mod expr_search;

mod stmt_search;

mod rules;

mod saturate;

mod nested_search;

mod splice_rules;

const ADD: &str = "int f(int a, int b) { int c; c = a + b; return c; }";
const ONE: &str = "void f(int a, int c) { c = a; }";
const TWO: &str = "void f(int a, int c, int d) { c = a; d = c; }";
const ASSIGN: &str = "(assign ?l ?r)";

fn code_base(src: &str) -> CodeBase {
    CodeBase::load(lower_translation_unit(&fold_constants(normalize(
        build_translation_unit(src),
    ))))
}

const SUM_AND_TWO: &str = "void f(int c, int d) { c = 1 + 1; d = 2; }";

fn code_base_with(src: &str, analysis: CAnalysis) -> CodeBase {
    CodeBase::load_with(
        lower_translation_unit(&fold_constants(normalize(build_translation_unit(src)))),
        analysis,
    )
}

fn span_of(src: &str, needle: &str) -> Span {
    let start = src.find(needle).unwrap();
    Span::new(start, start + needle.len())
}

fn statements(src: &str, tokens: &[&str]) -> usize {
    code_base(src).search_statements(tokens).unwrap().len()
}
