use super::{CodeBase, SearchError};
use crate::translate::build_translation_unit;
use crate::normalize::normalize;
use crate::span::Span;
use crate::subset::lower_translation_unit;

mod loading;

mod expr_search;

mod stmt_search;

mod rules;

mod saturate;

const ADD: &str = "int f(int a, int b) { int c; c = a + b; return c; }";
const ONE: &str = "void f(int a, int c) { c = a; }";
const TWO: &str = "void f(int a, int c, int d) { c = a; d = c; }";
const ASSIGN: &str = "(assign ?l ?r)";

fn code_base(src: &str) -> CodeBase {
    CodeBase::load(lower_translation_unit(&normalize(build_translation_unit(
        src,
    ))))
}

fn statements(src: &str, tokens: &[&str]) -> usize {
    code_base(src).search_statements(tokens).unwrap().len()
}
