//! `-e` and `!e` as expressions of their own, `+e` as `e`, and `~e` still unsupported.

use super::{lower, reported_kinds};
use crate::cast::dump;

/// The tree of `return <expr>;` in a one-statement function.
fn returned_tree(expr: &str) -> String {
    dump(&lower(&format!("int f(int x, int a, int b) {{ return {expr}; }}")))
}

fn unsupported(expr: &str) -> Vec<String> {
    reported_kinds(&lower(&format!("int f(int x, int a, int b) {{ return {expr}; }}")))
}

#[test]
fn a_negated_variable_translates_to_neg() {
    assert!(unsupported("-x").is_empty());
    assert!(returned_tree("-x").contains("Neg"), "{}", returned_tree("-x"));
}

#[test]
fn a_negated_compound_expression_translates_to_neg() {
    assert!(unsupported("-(a + b)").is_empty());
    assert!(returned_tree("-(a + b)").contains("Neg"));
}

#[test]
fn a_logical_not_translates_to_not() {
    assert!(unsupported("!x").is_empty());
    assert!(returned_tree("!x").contains("Not"), "{}", returned_tree("!x"));
}

#[test]
fn a_logical_not_of_a_comparison_translates_to_not() {
    assert!(unsupported("!(a > b)").is_empty());
    assert!(returned_tree("!(a > b)").contains("Not"));
}

#[test]
fn a_unary_plus_is_its_operand() {
    assert_eq!(returned_tree("+x"), returned_tree("x"));
    assert_eq!(returned_tree("+(a + b)"), returned_tree("(a + b)"));
}

#[test]
fn a_sign_touching_its_literal_stays_a_literal() {
    assert!(!returned_tree("-5").contains("Neg"));
}

#[test]
fn a_sign_apart_from_its_literal_is_a_neg() {
    assert!(returned_tree("- 5").contains("Neg"));
}

#[test]
fn a_negated_parenthesised_literal_is_a_neg() {
    assert!(returned_tree("-(5)").contains("Neg"));
}

#[test]
fn a_bitwise_not_stays_unsupported() {
    assert_eq!(unsupported("~x"), ["UnaryOp"]);
}

#[test]
fn nested_unary_operators_translate() {
    assert!(unsupported("-(-x)").is_empty());
    assert!(unsupported("!(!x)").is_empty());
    assert!(unsupported("!-x").is_empty());
}
