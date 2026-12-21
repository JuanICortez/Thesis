use super::{CodeBase, SearchError};
use crate::pipeline::lower_source;
use crate::span::Span;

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
    CodeBase::load(lower_source(src))
}

const SUM_AND_TWO: &str = "void f(int c, int d) { c = 1 + 1; d = 2; }";

fn span_of(src: &str, needle: &str) -> Span {
    let start = src.find(needle).unwrap();
    Span::new(start, start + needle.len())
}

fn statements(src: &str, tokens: &[&str]) -> usize {
    code_base(src).search_statements(tokens).unwrap().len()
}
