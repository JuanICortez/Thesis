//! `&e` and `*e` as expressions, and what may stand on the left of `=`.

use super::{first_function, lower, reported_kinds};
use crate::cast::*;

/// The value of `return <expr>;` in a one-statement function.
fn returned(expr: &str) -> ExprKind {
    let unit = lower(&format!("int f(int *p, int x, int a, int b) {{ return {expr}; }}"));
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => e.kind.clone(),
        other => panic!("expected Return, got {other:?}"),
    }
}

fn variable(expr: &Expression, name: &str) -> bool {
    matches!(&expr.kind, ExprKind::Variable(Identifier(n)) if n == name)
}

#[test]
fn a_dereference_of_a_variable_translates() {
    match returned("*p") {
        ExprKind::Deref(inner) => assert!(variable(&inner, "p")),
        other => panic!("expected Deref, got {other:?}"),
    }
}

#[test]
fn the_address_of_a_variable_translates() {
    match returned("&x") {
        ExprKind::AddrOf(inner) => assert!(variable(&inner, "x")),
        other => panic!("expected AddrOf, got {other:?}"),
    }
}

#[test]
fn the_address_of_a_dereference_translates() {
    match returned("&*p") {
        ExprKind::AddrOf(inner) => assert!(matches!(&inner.kind, ExprKind::Deref(_))),
        other => panic!("expected AddrOf, got {other:?}"),
    }
}

#[test]
fn the_address_of_anything_else_is_unsupported() {
    for source in ["&5", "&(a + b)"] {
        assert!(
            matches!(returned(source), ExprKind::Unsupported { kind } if kind == "AddrOf"),
            "{source}"
        );
    }
}

fn first_statement_kind(source: &str) -> StmtKind {
    let unit = lower(source);
    first_function(&unit).body.statements[0].kind.clone()
}

#[test]
fn a_store_through_a_pointer_is_an_assignment() {
    match first_statement_kind("void f(int *p) { *p = 1; }") {
        StmtKind::Assign { lhs, .. } => assert!(matches!(lhs.kind, ExprKind::Deref(_))),
        other => panic!("expected Assign, got {other:?}"),
    }
    assert!(matches!(
        first_statement_kind("void f(int x) { x = 1; }"),
        StmtKind::Assign { .. }
    ));
}

#[test]
fn any_other_assignment_target_is_unsupported() {
    let source = "void f(int x) { g() = 1; }";
    assert!(
        matches!(first_statement_kind(source), StmtKind::Unsupported { kind } if kind == "assign_target"),
        "{source}"
    );
}

#[test]
fn memory_expressions_are_not_reported_as_unsupported() {
    let unit = lower("void f(int *p, int x) { *p = x; p = &x; }");
    assert!(reported_kinds(&unit).is_empty());
}
