//! `if`, `while` and `for`, and the `break`/`continue` gaps inside them.

use super::reported_kinds;
use super::{first_function, lower};
use crate::cast::*;

#[test]
fn if_statements_lower() {
    let unit = lower("int f(int a) { if (a) { g(1); } else { g(2); } }");
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            assert!(matches!(&condition.kind, ExprKind::Variable(Identifier(n)) if n == "a"));
            assert_eq!(then_branch.statements.len(), 1);
            let else_branch = else_branch.as_ref().expect("an else branch");
            assert_eq!(else_branch.statements.len(), 1);
        }
        other => panic!("expected If, got {other:?}"),
    }
}

#[test]
fn an_if_without_else_has_no_else_branch() {
    let unit = lower("int f(int a) { if (a) { g(1); } }");
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::If { else_branch, .. } => assert!(else_branch.is_none()),
        other => panic!("expected If, got {other:?}"),
    }
}

/// The grammar allows any single statement as a branch. Both forms end up
/// as a `Compound`, and the braceless one takes the span of the statement
/// it wraps — there is no wider node to point at.
#[test]
fn braceless_branches_become_one_statement_compounds() {
    let src = "int f(int a) { if (a) return 1; else return 2; }";
    let unit = lower(src);
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            assert_eq!(then_branch.span.slice(src), "return 1;");
            assert!(matches!(
                then_branch.statements[0].kind,
                StmtKind::Return(Some(_))
            ));

            // The `else_clause` wrapper does not survive: the branch is its
            // child, so the span starts at `return`, not at `else`.
            let else_branch = else_branch.as_ref().expect("an else branch");
            assert_eq!(else_branch.span.slice(src), "return 2;");
        }
        other => panic!("expected If, got {other:?}"),
    }
}

/// `else if` is just an `if_statement` in the `else` position, so chains
/// nest and need no representation of their own.
#[test]
fn else_if_chains_nest_in_the_else_branch() {
    let unit = lower("int f(int a, int b) { if (a) { g(1); } else if (b) { g(2); } }");
    let StmtKind::If { else_branch, .. } = &first_function(&unit).body.statements[0].kind else {
        panic!("expected If");
    };

    let else_branch = else_branch.as_ref().expect("an else branch");
    assert_eq!(else_branch.statements.len(), 1);
    assert!(matches!(
        else_branch.statements[0].kind,
        StmtKind::If { .. }
    ));
}

/// `&&` is not in `BinOp` and deliberately never will be, so `a && b` is an
/// unmodelled *expression*. That must not cost us the `if` wrapped around
/// it: the statement still lowers, and the gap is reported at the condition
/// instead of swallowing both branches.
#[test]
fn an_unmodelled_condition_does_not_sink_the_if() {
    let src = "int f(int a, int b) { if (a && b) { g(1); } else { h(); } }";
    let unit = lower(src);

    let statement = &first_function(&unit).body.statements[0];
    assert!(matches!(statement.kind, StmtKind::If { .. }));

    let reported: Vec<_> = collect_unsupported(&unit)
        .iter()
        .map(|u| (u.kind.clone(), u.span.slice(src)))
        .collect();
    assert_eq!(reported, [("BinaryOp".to_string(), "a && b")]);
}

#[test]
fn while_statements_lower() {
    let unit = lower("int f(int n) { while (n < 10) { g(n); n = n + 1; } return n; }");
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::While { condition, body } => {
            assert!(matches!(
                &condition.kind,
                ExprKind::BinaryOp { op: BinOp::Lt, .. }
            ));
            assert_eq!(body.statements.len(), 2);
        }
        other => panic!("expected While, got {other:?}"),
    }
}

/// Same shape as a braceless `if` branch: the body is still a `Compound`,
/// and it takes the span of the statement it wraps.
#[test]
fn a_braceless_while_body_becomes_a_one_statement_compound() {
    let src = "int f(int n) { while (n) n = n - 1; return n; }";
    let unit = lower(src);
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::While { body, .. } => {
            assert_eq!(body.span.slice(src), "n = n - 1");
            assert!(matches!(body.statements[0].kind, StmtKind::Assign { .. }));
        }
        other => panic!("expected While, got {other:?}"),
    }
}

/// `do { .. } while (c);` runs its body once before the first test, so it is
/// a different statement — not a `while` with the fields in another order.
#[test]
fn do_while_lowers_to_its_own_node_not_a_while() {
    let unit = lower("int f(int n) { do { n = n - 1; } while (n); return n; }");
    let StmtKind::DoWhile { body, condition } = &first_function(&unit).body.statements[0].kind
    else {
        panic!("expected DoWhile");
    };
    assert_eq!(body.statements.len(), 1);
    assert!(matches!(&condition.kind, ExprKind::Variable(Identifier(n)) if n == "n"));
}

#[test]
fn a_braceless_do_while_body_becomes_a_one_statement_compound() {
    let unit = lower("int f(int n) { do n--; while (n); return n; }");
    let StmtKind::DoWhile { body, .. } = &first_function(&unit).body.statements[0].kind else {
        panic!("expected DoWhile");
    };
    assert!(matches!(
        &body.statements[..],
        [Statement {
            kind: StmtKind::IncDec { .. },
            ..
        }]
    ));
}

#[test]
fn continue_inside_a_do_while_lowers() {
    let unit = lower("int f(int n) { do { if (n) continue; n--; } while (n); return n; }");
    assert!(collect_unsupported(&unit).is_empty());
}

fn first_for(src: &str) -> (Vec<Statement>, Option<Expression>, Vec<Statement>, Compound) {
    let unit = lower(src);
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => (init.clone(), condition.clone(), step.clone(), body.clone()),
        other => panic!("expected For, got {other:?}"),
    }
}

#[test]
fn for_statements_lower() {
    let (init, condition, step, body) =
        first_for("int f(int n) { for (int i = 0; i < n; i++) { g(i); } return 0; }");
    assert!(matches!(
        &init[..],
        [Statement {
            kind: StmtKind::Declaration { .. },
            ..
        }]
    ));
    assert!(matches!(
        condition,
        Some(Expression {
            kind: ExprKind::BinaryOp { .. },
            ..
        })
    ));
    assert!(matches!(
        &step[..],
        [Statement {
            kind: StmtKind::IncDec { .. },
            ..
        }]
    ));
    assert_eq!(body.statements.len(), 1);
}

/// `for (;;)` has no condition, which means *true*; it must not be
/// confused with a loop whose condition lowered to something.
#[test]
fn omitted_for_clauses_are_empty_not_defaulted() {
    let (init, condition, step, _) = first_for("int f(void) { for (;;) { } return 0; }");
    assert!(init.is_empty() && condition.is_none() && step.is_empty());
}

#[test]
fn comma_separated_for_clauses_are_sequences() {
    let (init, _, step, _) =
        first_for("int f(int n) { for (int i = 0, j = n; i < j; i++, j--) { } return 0; }");
    assert_eq!(init.len(), 2);
    assert!(matches!(
        &step[..],
        [
            Statement {
                kind: StmtKind::IncDec {
                    op: IncDecOp::Inc,
                    ..
                },
                ..
            },
            Statement {
                kind: StmtKind::IncDec {
                    op: IncDecOp::Dec,
                    ..
                },
                ..
            },
        ]
    ));

    let (init, _, _, _) =
        first_for("int f(int i, int j) { for (i = 0, j = 1; i < j; i += 2) { } return 0; }");
    assert!(matches!(
        &init[..],
        [
            Statement {
                kind: StmtKind::Assign { .. },
                ..
            },
            Statement {
                kind: StmtKind::Assign { .. },
                ..
            },
        ]
    ));
}

#[test]
fn a_braceless_for_body_becomes_a_one_statement_compound() {
    let (_, _, _, body) = first_for("int f(int n) { for (; n; n--) g(n); return 0; }");
    assert_eq!(body.statements.len(), 1);
}

#[test]
fn continue_inside_a_for_lowers() {
    let unit = lower("int f(int n) { for (; n; n--) { if (n) continue; } return 0; }");
    assert!(collect_unsupported(&unit).is_empty());
}

/// A `break` or `continue` is a statement of its own, wherever the loop puts it.
#[test]
fn break_and_continue_lower_inside_a_loop() {
    let unit = lower("int f(int n) { while (n) { if (n) continue; break; } return n; }");
    assert!(collect_unsupported(&unit).is_empty());

    let StmtKind::While { body, .. } = &first_function(&unit).body.statements[0].kind else {
        panic!("expected While");
    };
    let StmtKind::If { then_branch, .. } = &body.statements[0].kind else {
        panic!("expected If");
    };
    assert!(matches!(then_branch.statements[0].kind, StmtKind::Continue));
    assert!(matches!(body.statements[1].kind, StmtKind::Break));
}

/// `switch` is still `Unsupported` and takes its body with it, so the `break`
/// that ends a `case` is not lowered as if it left an enclosing loop.
#[test]
fn a_break_inside_a_switch_is_not_mistaken_for_a_loop_exit() {
    let src = "int f(int n) { while (n) { switch (n) { case 1: break; } } return n; }";
    let unit = lower(src);
    assert_eq!(reported_kinds(&unit), ["Switch"]);
}

/// Nesting is the case stage 3's walk cares about: a loop inside a branch
/// inside a loop has to come back as three levels of tree, not a flat list.
#[test]
fn loops_and_branches_nest_in_each_other() {
    let unit = lower("int f(int n) { while (n) { if (n) { while (n) { g(n); } } } return n; }");
    let StmtKind::While { body, .. } = &first_function(&unit).body.statements[0].kind else {
        panic!("expected While");
    };
    let StmtKind::If { then_branch, .. } = &body.statements[0].kind else {
        panic!("expected If inside the loop");
    };
    assert!(matches!(
        then_branch.statements[0].kind,
        StmtKind::While { .. }
    ));
}

/// The walker has to reach inside a branch, and through a loop nested in
/// one. An unmodelled construct that never showed up in the report would be
/// exactly the silent drop this stage's contract is about — and it would
/// understate coverage in the evaluation numbers too.
#[test]
fn unsupported_nodes_inside_branches_are_still_reported() {
    let src = "int f(int a) { if (a) { while (a) { goto end; } } else { g(\"x\"); } }";
    let found: Vec<_> = collect_unsupported(&lower(src))
        .iter()
        .map(|u| u.kind.clone())
        .collect();
    assert_eq!(found, ["Goto", "Constant"]);
}

#[test]
fn an_error_inside_an_if_body_keeps_the_if() {
    let unit = lower("int f(int x) { if (x) { x @ 3; } return x; }");
    let statements = &first_function(&unit).body.statements;

    let StmtKind::If { then_branch, .. } = &statements[0].kind else {
        panic!("expected If, got {:?}", statements[0].kind);
    };
    assert!(matches!(
        &then_branch.statements[0].kind,
        StmtKind::Unsupported { kind } if kind == "ERROR"
    ));
    assert!(matches!(statements[1].kind, StmtKind::Return(Some(_))));
}
