use super::{CodeBase, SearchError};
use crate::abt::lower_translation_unit;
use crate::lower::build_translation_unit;
use crate::normalize::normalize;
use crate::span::Span;

mod loading;

mod expr_search;

mod stmt_search;

const ADD: &str = "int f(int a, int b) { int c; c = a + b; return c; }";
const ONE: &str = "void f(int a, int c) { c = a; }";
const TWO: &str = "void f(int a, int c, int d) { c = a; d = c; }";
const ASSIGN: &str = "(assign ?l ?r)";

pub(super) fn code_base(src: &str) -> CodeBase {
    CodeBase::load(lower_translation_unit(&normalize(build_translation_unit(
        src,
    ))))
}

pub(super) fn statements(src: &str, tokens: &[&str]) -> usize {
    code_base(src).search_statements(tokens).unwrap().len()
}

pub(super) fn texts<'a>(src: &'a str, spans: &[Span]) -> Vec<&'a str> {
    spans.iter().map(|s| s.slice(src)).collect()
}
