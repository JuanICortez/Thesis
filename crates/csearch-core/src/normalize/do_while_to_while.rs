//! `do { body } while (cond);` → `while (1) { body; if (cond == 0) { break; } }`.

use super::for_to_while::holds_unsupported;
use crate::cast::{
    BinOp, Compound, ExprKind, Expression, ItemKind, Statement, StmtKind, TranslationUnit,
};
use crate::span::Span;

/// Rewrites `do`-`while` loops into `while` loops so stage 3 sees one loop form.
///
/// The test moves to the end of the body as an early exit. `cond == 0` is the
/// negation of any scalar `cond`, so no `!` is needed; flipping `<` into `>=`
/// instead would be wrong for a NaN. Duplicating the body (`B; while (c) { B }`)
/// is not an option: it redeclares what `B` declares, and a `continue` or
/// `break` in the first copy would have no loop to target.
///
/// **Soundness trap: `continue`.** In a real `do`-`while`, `continue` jumps to
/// the condition; in the naive translation it jumps to the top of the loop and
/// skips the exit test, the loop's only way out. `do { if (err) continue; ..
/// } while (0);` would never terminate. Each `continue` that targets the loop
/// therefore becomes `if (cond == 0) { break; } continue;`, so every path
/// tests the condition exactly once. A `continue` inside a nested loop targets
/// that loop and is left alone. `break` leaves the loop in both forms.
///
/// In C the condition cannot see the body's declarations, but after the rewrite
/// it sits inside the body, where an `int x` captures the `x` it meant from
/// outside. That is accepted: stage 3 binds names, and renaming was dropped by
/// the "meaning over soundness" decision in the plan.
///
/// A loop is rewritten only when all of these hold, and is otherwise left as
/// it was:
///
/// **1. The body holds no `Unsupported` statement.** It could hide a `continue`
/// that targets this loop, which could not then be given its exit test.
///
/// **2. The condition holds no `Unsupported` expression.** A `continue` copies
/// the condition, which would add an `Unsupported` node.
///
/// Duplicating the condition is sound even when it has side effects (`while
/// (g())`): each path still evaluates it exactly once.
pub(super) fn do_while_to_while(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            rewrite_compound(&mut function.body);
        }
    }
    unit
}

fn rewrite_compound(compound: &mut Compound) {
    for statement in &mut compound.statements {
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                rewrite_compound(then_branch);
                if let Some(else_branch) = else_branch {
                    rewrite_compound(else_branch);
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => rewrite_compound(body),
            _ => {}
        }

        if let StmtKind::DoWhile { body, condition } = &statement.kind {
            if can_rewrite(body, condition) {
                let span = statement.span;
                statement.kind = rewritten(body.clone(), condition, span);
            }
        }
    }
}

fn can_rewrite(body: &Compound, condition: &Expression) -> bool {
    is_readable(condition) && !holds_unsupported(body)
}

fn rewritten(mut body: Compound, condition: &Expression, span: Span) -> StmtKind {
    exit_before_continue(&mut body, condition, span);
    body.statements.push(exit_test(condition, span));
    StmtKind::While {
        condition: Expression::new(ExprKind::Int(1), span),
        body,
    }
}

/// `if (condition == 0) { break; }`.
fn exit_test(condition: &Expression, span: Span) -> Statement {
    let zero = Expression::new(ExprKind::Int(0), condition.span);
    let negated = Expression::new(
        ExprKind::BinaryOp {
            op: BinOp::Eq,
            lhs: Box::new(condition.clone()),
            rhs: Box::new(zero),
        },
        condition.span,
    );
    let leave = Compound {
        statements: vec![Statement::new(StmtKind::Break, span)],
        span,
    };
    Statement::new(
        StmtKind::If {
            condition: negated,
            then_branch: leave,
            else_branch: None,
        },
        span,
    )
}

/// Whether `expression` holds no `Unsupported` node.
fn is_readable(expression: &Expression) -> bool {
    match &expression.kind {
        ExprKind::Variable(_) | ExprKind::Int(_) | ExprKind::String(_) => true,
        ExprKind::BinaryOp { lhs, rhs, .. } => is_readable(lhs) && is_readable(rhs),
        ExprKind::Call { args, .. } => args.iter().all(is_readable),
        ExprKind::Unsupported { .. } => false,
    }
}

/// Prefixes every `continue` that targets the loop whose body this is with the
/// exit test. Nested loops are not searched: a `continue` in one of them
/// targets that loop.
fn exit_before_continue(compound: &mut Compound, condition: &Expression, span: Span) {
    let statements = std::mem::take(&mut compound.statements);
    for mut statement in statements {
        match &mut statement.kind {
            StmtKind::Continue => compound.statements.push(exit_test(condition, span)),
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                exit_before_continue(then_branch, condition, span);
                if let Some(else_branch) = else_branch {
                    exit_before_continue(else_branch, condition, span);
                }
            }
            _ => {}
        }
        compound.statements.push(statement);
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;
    use crate::cast::{dump, print};

    fn rewritten(src: &str) -> String {
        print(&do_while_to_while(lower(src))).expect("the corpus here is fully modelled")
    }

    fn unchanged(src: &str) {
        let before = lower(src);
        let after = do_while_to_while(before.clone());
        assert_eq!(dump(&before), dump(&after), "{src}");
    }

    #[test]
    fn the_test_moves_to_the_end_as_an_early_exit() {
        assert_eq!(
            rewritten("int f(int n) { do { n--; } while (n < 5); return n; }"),
            "int f(int n) {\n    \
                 while (1) {\n        \
                     n--;\n        \
                     if (n < 5 == 0) {\n            \
                         break;\n        \
                     }\n    \
                 }\n    \
                 return n;\n\
             }\n",
        );
    }

    /// The trap: `continue` must still reach the condition.
    #[test]
    fn a_continue_gets_the_exit_test_before_it() {
        assert_eq!(
            rewritten("int f(int n) { do { if (n) { continue; } g(n); } while (0); return 0; }"),
            "int f(int n) {\n    \
                 while (1) {\n        \
                     if (n) {\n            \
                         if (0 == 0) {\n                \
                             break;\n            \
                         }\n            \
                         continue;\n        \
                     }\n        \
                     g(n);\n        \
                     if (0 == 0) {\n            \
                         break;\n        \
                     }\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    #[test]
    fn every_continue_is_covered_including_else_branches() {
        let out = rewritten(
            "int f(int n) { do { if (n) { continue; } else { continue; } } while (n); return 0; }",
        );
        assert_eq!(out.matches("continue;").count(), 2, "{out}");
        assert_eq!(out.matches("break;").count(), 3, "{out}");
    }

    /// The `continue` targets the inner `while`, which re-tests its own
    /// condition; the outer exit test must not be copied in front of it.
    #[test]
    fn a_continue_for_a_nested_loop_is_left_alone() {
        let out = rewritten("int f(int n) { do { while (n) { continue; } } while (n); return 0; }");
        assert_eq!(out.matches("break;").count(), 1, "{out}");
    }

    #[test]
    fn a_break_does_not_block_the_rewrite() {
        let out = rewritten("int f(int n) { do { if (n) { break; } } while (n); return 0; }");
        assert!(!out.contains("do"), "{out}");
        assert_eq!(out.matches("break;").count(), 2, "{out}");
    }

    #[test]
    fn nested_and_enclosed_loops_are_rewritten() {
        let out = rewritten(
            "int f(int n) { if (n) { do { do { n--; } while (n); } while (n); } return 0; }",
        );
        assert!(!out.contains("do"), "{out}");
        assert_eq!(out.matches("while (1)").count(), 2, "{out}");
    }

    /// Side effects in the condition are evaluated once per path, so a call
    /// is no reason to decline.
    #[test]
    fn a_condition_with_a_call_is_rewritten() {
        let out = rewritten("int f(int n) { do { n--; } while (g(n)); return n; }");
        assert!(out.contains("(g(n) == 0)"), "{out}");
    }

    #[test]
    fn declines_when_the_body_hides_a_statement() {
        unchanged("int f(int n) { do { switch (n) { case 1: continue; } } while (n); return 0; }");
    }

    #[test]
    fn declines_when_the_condition_hides_an_expression() {
        unchanged("int f(int n) { do { n--; } while (n ? 1 : 0); return 0; }");
    }

    /// Capture is accepted: the body's `x` is left as written.
    #[test]
    fn a_declaration_the_condition_reads_is_not_renamed() {
        let out = rewritten("int f(int x) { do { int x = g(); h(x); } while (x); return 0; }");
        assert!(!out.contains("do") && !out.contains("x_1"), "{out}");
        assert!(out.contains("int x = g();"), "{out}");
    }

    #[test]
    fn a_declaration_the_condition_does_not_read_is_left_alone() {
        let out = rewritten("int f(int n) { do { int t = g(n); n = t; } while (n); return 0; }");
        assert!(!out.contains("do"), "{out}");
        assert!(
            out.contains("int t = g(n);") && out.contains("n = t;"),
            "{out}"
        );
    }

    #[test]
    fn declining_an_inner_loop_does_not_stop_the_outer_one() {
        let out = dump(&do_while_to_while(lower(
            "int f(int n) { do { do { n--; } while (n ? 1 : 0); } while (n); return 0; }",
        )));
        assert_eq!(out.matches("DoWhile").count(), 1, "{out}");
        assert_eq!(
            out.matches("While").count() - out.matches("DoWhile").count(),
            1,
            "{out}"
        );
    }

    #[test]
    fn the_synthesized_parts_span_the_loop_they_came_from() {
        let src = "int f(void) { do { } while (g()); }";
        let unit = do_while_to_while(lower(src));
        let function = unit.functions().next().expect("one function");
        match &function.body.statements[0].kind {
            StmtKind::While { condition, .. } => {
                assert_eq!(
                    &src[condition.span.start..condition.span.end],
                    "do { } while (g());"
                )
            }
            other => panic!("expected While, got {other:?}"),
        }
    }
}
