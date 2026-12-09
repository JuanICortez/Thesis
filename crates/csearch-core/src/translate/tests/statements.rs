//! Declarations, assignments, and what stays `Unsupported`.

use super::reported_kinds;
use super::{first_function, lower};
use crate::cast::*;

/// Regression: the C grammar field is `right`, not `rhs`.
#[test]
fn plain_assignment_lowers() {
    let unit = lower("int f() { int a; a = 2; }");
    let stmts = &first_function(&unit).body.statements;
    match &stmts[1].kind {
        StmtKind::Assign { lhs, rhs } => {
            assert!(matches!(&lhs.kind, ExprKind::Variable(Identifier(n)) if n == "a"));
            assert!(matches!(rhs.kind, ExprKind::Int(2)));
        }
        other => panic!("expected Assign, got {other:?}"),
    }
}

/// Regression: nested declarators used to be asserted as `identifier`.
#[test]
fn nested_declarators_lower() {
    let unit = lower("int f() { int *p; int a[10]; int **q; }");
    let names: Vec<_> = first_function(&unit)
        .body
        .statements
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Declaration { name, .. } => name.0.clone(),
            other => panic!("expected Declaration, got {other:?}"),
        })
        .collect();
    assert_eq!(names, ["p", "a", "q"]);
}

/// One `Declaration` per declarator, in source order, so that stage 2 never
/// has to split a declaration.
#[test]
fn multiple_declarators_lower_to_one_declaration_each() {
    let unit = lower("int f() { int a = 1, b = a + 1, *c; }");
    let decls: Vec<_> = first_function(&unit)
        .body
        .statements
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Declaration { name, value } => (name.0.clone(), value.is_some()),
            other => panic!("expected Declaration, got {other:?}"),
        })
        .collect();
    assert_eq!(
        decls,
        [("a".into(), true), ("b".into(), true), ("c".into(), false)]
    );
}

/// The same holds for a `for` initializer, which is lowered separately.
#[test]
fn for_init_declarators_lower_to_one_declaration_each() {
    let unit = lower("int f() { for (int i = 0, j = 1; i < j; i++) { } }");
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::For { init, .. } => {
            let names: Vec<_> = init
                .iter()
                .map(|s| match &s.kind {
                    StmtKind::Declaration { name, .. } => name.0.clone(),
                    other => panic!("expected Declaration, got {other:?}"),
                })
                .collect();
            assert_eq!(names, ["i", "j"]);
        }
        other => panic!("expected For, got {other:?}"),
    }
}

#[test]
fn spans_slice_back_to_source() {
    let src = "int f() { return 1 + 2; }";
    let unit = lower(src);
    let ret = &first_function(&unit).body.statements[0];
    assert_eq!(ret.span.slice(src), "return 1 + 2;");
    match &ret.kind {
        StmtKind::Return(Some(e)) => assert_eq!(e.span.slice(src), "1 + 2"),
        other => panic!("expected Return, got {other:?}"),
    }
}

#[test]
fn unmodelled_statements_become_unsupported() {
    let unit = lower("int f() { switch (1) { } goto end; }");
    let kinds: Vec<_> = first_function(&unit)
        .body
        .statements
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Unsupported { kind } => kind.clone(),
            other => panic!("expected Unsupported, got {other:?}"),
        })
        .collect();
    assert_eq!(kinds, ["Switch", "Goto"]);
}

/// Regression, and the reason this node exists: the operator used to be
/// read past entirely, so `a += 2` lowered to `a = 2`. Asserting the
/// operator *and* that the node is not an `Assign` pins both halves.
#[test]
fn compound_assignment_keeps_its_operator() {
    let cases = [
        ("+=", AssignOp::Add),
        ("-=", AssignOp::Sub),
        ("*=", AssignOp::Mul),
        ("/=", AssignOp::Div),
    ];

    for (text, expected) in cases {
        let unit = lower(&format!("int f() {{ int a; a {text} 2; }}"));
        match &first_function(&unit).body.statements[1].kind {
            StmtKind::CompoundAssign { op, .. } => assert_eq!(*op, expected, "for `{text}`"),
            other => panic!("expected CompoundAssign for `{text}`, got {other:?}"),
        }
    }
}

/// The compound assignments with no `BinOp` to desugar into. Modelling one
/// would leave stage 2 holding a node it cannot rewrite, so lowering stops
/// here instead — the same trade as `%` and the bitwise operators.
#[test]
fn compound_assignments_without_a_binop_stay_unsupported() {
    for text in ["%=", "&=", "|=", "^=", "<<=", ">>="] {
        let unit = lower(&format!("int f() {{ int a; a {text} 2; }}"));
        assert!(
            matches!(
                &first_function(&unit).body.statements[1].kind,
                StmtKind::Unsupported { kind } if kind == "Assignment"
            ),
            "`{text}` should not be modelled",
        );
    }
}

#[test]
fn increment_and_decrement_statements_lower_prefix_or_postfix() {
    let unit = lower("int f() { int i; i++; ++i; i--; --i; }");
    let ops: Vec<_> = first_function(&unit).body.statements[1..]
        .iter()
        .map(|statement| match &statement.kind {
            StmtKind::IncDec { op, target } => {
                assert!(matches!(&target.kind, ExprKind::Variable(Identifier(n)) if n == "i"));
                *op
            }
            other => panic!("expected IncDec, got {other:?}"),
        })
        .collect();
    assert_eq!(
        ops,
        [IncDecOp::Inc, IncDecOp::Inc, IncDecOp::Dec, IncDecOp::Dec]
    );
}

#[test]
fn increment_in_value_position_stays_unsupported() {
    let unit = lower("int f() { int i = 0; int j = i++; return j; }");
    assert_eq!(reported_kinds(&unit), ["UnaryOp"]);
}

#[test]
fn increment_of_an_unmodelled_target_is_one_local_unsupported() {
    let unit = lower("int f(int *p) { p->n++; return 0; }");
    assert!(matches!(
        &first_function(&unit).body.statements[0].kind,
        StmtKind::IncDec { target, .. } if matches!(&target.kind, ExprKind::Unsupported { .. })
    ));
    assert_eq!(reported_kinds(&unit), ["StructRef"]);
}

#[test]
fn collect_unsupported_reports_kind_and_span() {
    let src = "int f() { goto end; return 1 + \"x\"; }";
    let found = collect_unsupported(&lower(src));
    let reported: Vec<_> = found
        .iter()
        .map(|u| (u.kind.as_str(), u.span.slice(src)))
        .collect();
    assert_eq!(reported, [("Goto", "goto end;"), ("Constant", "\"x\""),]);
}

#[test]
fn a_broken_statement_keeps_its_function() {
    let unit = lower("int f(int x) { x = 1; @@@; return x; }");
    let statements = &first_function(&unit).body.statements;

    assert!(matches!(statements[0].kind, StmtKind::Assign { .. }));
    assert!(matches!(
        statements.last().expect("a statement").kind,
        StmtKind::Return(Some(_))
    ));
    assert!(reported_kinds(&unit).contains(&"ERROR".to_string()));
}

/// The error is an extra child of the expression, so lifting its fields
/// alone would read `x = = 2` as `x = 2` and lose the error.
#[test]
fn a_malformed_assignment_is_one_local_unsupported() {
    let unit = lower("int f(int x) { x = = 2; return x; }");
    let statements = &first_function(&unit).body.statements;

    assert_eq!(reported_kinds(&unit), ["assignment_expression"]);
    assert!(matches!(statements[1].kind, StmtKind::Return(Some(_))));
}

/// tree-sitter has already repaired the structure, so nothing is lost and
/// nothing is unsupported.
#[test]
fn a_missing_semicolon_is_repaired_not_reported() {
    let unit = lower("int f(int x) { x = 1 return x; }");

    assert!(reported_kinds(&unit).is_empty());
    assert_eq!(first_function(&unit).body.statements.len(), 2);
}

#[test]
fn a_gnu_asm_label_on_a_local_keeps_the_declaration() {
    let unit = lower("int f(int x) { int y __asm__(\"y\"); return x; }");
    let statements = &first_function(&unit).body.statements;

    assert!(matches!(
        &statements[0].kind,
        StmtKind::Declaration { name, .. } if name.0 == "y"
    ));
    assert!(matches!(
        &statements[1].kind,
        StmtKind::Unsupported { kind } if kind == "gnu_asm_expression"
    ));
}
