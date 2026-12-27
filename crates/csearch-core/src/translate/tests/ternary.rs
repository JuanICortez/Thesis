//! `c ? a : b` as an expression of its own, wherever an expression may stand.

use super::{first_function, lower, reported_kinds};
use crate::cast::{dump, ExprKind, Identifier, StmtKind};

fn unit_of(body: &str) -> crate::cast::TranslationUnit {
    lower(&format!("int f(int c, int d, int a, int b, int e) {{ {body} }}"))
}

fn unsupported(body: &str) -> Vec<String> {
    reported_kinds(&unit_of(body))
}

fn returned_tree(expr: &str) -> String {
    dump(&unit_of(&format!("return {expr};")))
}

fn variable(kind: &ExprKind, name: &str) -> bool {
    matches!(kind, ExprKind::Variable(Identifier(n)) if n == name)
}

#[test]
fn a_ternary_translates_to_a_ternary_node() {
    assert!(unsupported("return c ? a : b;").is_empty());
    assert!(returned_tree("c ? a : b").contains("Ternary"), "{}", returned_tree("c ? a : b"));
}

#[test]
fn the_ternary_keeps_its_condition_and_both_values_in_order() {
    let unit = unit_of("return c ? a : b;");
    let StmtKind::Return(Some(value)) = &first_function(&unit).body.statements[0].kind else {
        panic!("expected a return");
    };
    let ExprKind::Ternary { condition, if_true, if_false } = &value.kind else {
        panic!("expected a Ternary, got {:?}", value.kind);
    };
    assert!(variable(&condition.kind, "c"));
    assert!(variable(&if_true.kind, "a"));
    assert!(variable(&if_false.kind, "b"));
}

#[test]
fn ternaries_nest_to_the_right_without_parentheses() {
    assert!(unsupported("return c ? a : d ? b : e;").is_empty());
    let unit = unit_of("return c ? a : d ? b : e;");
    let StmtKind::Return(Some(value)) = &first_function(&unit).body.statements[0].kind else {
        panic!("expected a return");
    };
    let ExprKind::Ternary { if_false, .. } = &value.kind else { panic!("expected a Ternary") };
    assert!(matches!(if_false.kind, ExprKind::Ternary { .. }));
}

#[test]
fn a_ternary_stands_in_any_expression_position() {
    for body in [
        "a = c ? b : e; return a;",
        "int v = c ? a : b; return v;",
        "return 1 + (c ? a : b);",
        "return g(c ? a : b);",
        "if (c ? a : b) { return 1; } return 0;",
        "while (c ? a : b) { a = a - 1; } return 0;",
    ] {
        assert!(unsupported(body).is_empty(), "{body}: {:?}", unsupported(body));
    }
}

#[test]
fn a_ternary_whose_operand_is_unsupported_reports_only_that_operand() {
    assert_eq!(unsupported("return c ? ~a : b;"), ["UnaryOp"]);
}
