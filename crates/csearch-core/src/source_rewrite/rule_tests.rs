//! One behaviour per rule family, observed on the rewritten text.
use super::rewrite_source;

fn rewritten(src: &str) -> String {
    rewrite_source(src).text
}

#[test]
fn incdec_statements_become_assignments() {
    let out = rewritten("int f(int i) { i++; i--; ++i; --i; return i; }");
    assert!(out.contains("i = i + 1; i = i - 1; i = i + 1; i = i - 1;"), "{out}");
}

#[test]
fn an_incdec_on_a_non_identifier_is_left_alone() {
    let src = "int f(int *arr, int i) { arr[i++]++; return i; }";
    assert_eq!(rewritten(src), src);
}

#[test]
fn a_comma_statement_splits_over_rounds() {
    let out = rewritten("int f(int a, int b, int c) { a = 1, b = 2, c = 3; return a; }");
    assert!(out.contains("a = 1; b = 2; c = 3;"), "{out}");
}

#[test]
fn a_comma_statement_without_a_block_parent_is_left_alone() {
    let src = "int f(int a, int b, int c) { if (c) a = 1, b = 2; return a; }";
    assert_eq!(rewritten(src), src);
}
