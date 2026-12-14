//! Literals, operators and calls.

use super::reported_kinds;
use super::{first_function, lower};
use crate::cast::*;

#[test]
fn unmodelled_expressions_become_unsupported() {
    let unit = lower(r#"int f() { return "hi"; }"#);
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => assert!(matches!(
            &e.kind,
            ExprKind::Unsupported { kind } if kind == "Constant"
        )),
        other => panic!("expected Return, got {other:?}"),
    }
}

#[test]
fn integer_literals_parse_by_radix() {
    let unit = lower("int f() { int a = 0x1f; int b = 010; int c = 42u; int d = 1.5; }");
    let values: Vec<_> = first_function(&unit)
        .body
        .statements
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Declaration { value: Some(v), .. } => v.kind.clone(),
            other => panic!("expected initialised Declaration, got {other:?}"),
        })
        .collect();
    assert!(matches!(values[0], ExprKind::Int(31)));
    assert!(matches!(values[1], ExprKind::Int(8)));
    assert!(matches!(values[2], ExprKind::Int(42)));
    // A float is not an i64 — better unsupported than silently 0.
    assert!(matches!(&values[3], ExprKind::Unsupported { kind } if kind == "Constant"));
}

#[test]
fn comparison_operators_lower() {
    let cases = [
        ("a < b", BinOp::Lt),
        ("a > b", BinOp::Gt),
        ("a <= b", BinOp::Le),
        ("a >= b", BinOp::Ge),
        ("a == b", BinOp::Eq),
        ("a != b", BinOp::Ne),
    ];

    for (source_op, expected) in cases {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => match &expression.kind {
                ExprKind::BinaryOp { op, .. } => assert_eq!(*op, expected, "for `{source_op}`"),
                other => panic!("expected BinaryOp for `{source_op}`, got {other:?}"),
            },
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

#[test]
fn logical_operators_lower() {
    let cases = [("a && b", BinOp::And), ("a || b", BinOp::Or)];

    for (source_op, expected) in cases {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => match &expression.kind {
                ExprKind::BinaryOp { op, .. } => assert_eq!(*op, expected, "for `{source_op}`"),
                other => panic!("expected BinaryOp for `{source_op}`, got {other:?}"),
            },
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

#[test]
fn remainder_and_bitwise_operators_stay_unsupported() {
    for source_op in ["a % b", "a & b", "a | b", "a << b"] {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => assert!(
                matches!(&expression.kind, ExprKind::Unsupported { kind } if kind == "BinaryOp"),
                "expected `{source_op}` to be unsupported, got {:?}",
                expression.kind,
            ),
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

/// A missing operand is an empty `identifier`; lifting it as-is would
/// produce a variable with no name.
#[test]
fn a_missing_operand_is_unsupported_inside_its_expression() {
    let unit = lower("int f(int x) { return x + ; }");

    assert_eq!(reported_kinds(&unit), ["identifier"]);
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => {
            assert!(matches!(&e.kind, ExprKind::BinaryOp { op: BinOp::Add, .. }))
        }
        other => panic!("expected Return, got {other:?}"),
    }
}
