//! `do { body } while (cond);` → `while (1) { body; if (cond == 0) { break; } }`.

use std::collections::HashSet;

use super::for_to_while::holds_unsupported;
use super::rename::{fresh_name, is_readable, names_in, rename_statements};
use crate::cast::{
    BinOp, Compound, ExprKind, Expression, Identifier, ItemKind, Statement, StmtKind,
    TranslationUnit,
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
/// **Soundness trap: capture.** In C the condition cannot see the body's
/// declarations, but after the rewrite it sits inside the body, where an
/// `int x` would capture the `x` it meant from outside. A declaration of a name
/// the condition reads is therefore renamed to a fresh `x_1`, `x_2`, … (see
/// [`super::rename`]). Only the declaration's own scope is renamed — it and
/// every statement after it in its block — because an earlier `g(x)` in the
/// body still means the outer `x`. Only blocks that hold an exit test are
/// searched: the body itself, and the branches of an `if` that hold a
/// `continue`.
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
/// **3. Any rename that is needed can be done.** It cannot when the function
/// holds an `Unsupported` node anywhere: it could mention the fresh name, which
/// [`fresh_name`] only checks against the modelled tree.
///
/// Duplicating the condition is sound even when it has side effects (`while
/// (g())`): each path still evaluates it exactly once.
pub(super) fn do_while_to_while(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            let mut names = Names {
                taken: names_in(function),
                can_rename: is_readable(&function.body.statements),
            };
            rewrite_compound(&mut function.body, &mut names);
        }
    }
    unit
}

/// What the loops of one function need to know about its names.
struct Names {
    /// Every name in use, including the fresh ones already handed out.
    taken: HashSet<Identifier>,
    /// Whether the whole function is readable, so a fresh name cannot collide
    /// with one hidden in an `Unsupported` node.
    can_rename: bool,
}

fn rewrite_compound(compound: &mut Compound, names: &mut Names) {
    for statement in &mut compound.statements {
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                rewrite_compound(then_branch, names);
                if let Some(else_branch) = else_branch {
                    rewrite_compound(else_branch, names);
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => rewrite_compound(body, names),
            _ => {}
        }

        if let StmtKind::DoWhile { body, condition } = &statement.kind {
            if let Some(body) = prepare(body, condition, names) {
                let span = statement.span;
                statement.kind = rewritten(body, condition, span);
            }
        }
    }
}

/// The body with every capturing declaration renamed, or `None` if the loop
/// must stay a `do`-`while`. Only commits to `names` when it succeeds.
fn prepare(body: &Compound, condition: &Expression, names: &mut Names) -> Option<Compound> {
    let mut read = HashSet::new();
    if !variables_in(condition, &mut read) || holds_unsupported(body) {
        return None;
    }

    let mut taken = names.taken.clone();
    let body = avoid_capture(body, &read, &mut taken, names.can_rename)?;
    names.taken = taken;
    Some(body)
}

/// Renames, in every block that holds an exit test, each declaration of a name
/// in `read` to a fresh one, throughout that declaration's scope.
fn avoid_capture(
    compound: &Compound,
    read: &HashSet<Identifier>,
    taken: &mut HashSet<Identifier>,
    can_rename: bool,
) -> Option<Compound> {
    let mut statements = compound.statements.clone();
    for index in 0..statements.len() {
        match &statements[index].kind {
            StmtKind::Declaration { name, .. } if read.contains(name) => {
                if !can_rename {
                    return None;
                }
                let name = name.clone();
                let fresh = fresh_name(&name, taken);
                taken.insert(fresh.clone());
                let renamed = rename_statements(&statements[index..], &name, &fresh)?;
                statements.splice(index.., renamed);
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let mut branch = |branch: &Compound| {
                    if holds_continue(branch) {
                        avoid_capture(branch, read, taken, can_rename)
                    } else {
                        Some(branch.clone())
                    }
                };
                let then_branch = branch(then_branch)?;
                let else_branch = match else_branch {
                    Some(else_branch) => Some(branch(else_branch)?),
                    None => None,
                };
                statements[index].kind = StmtKind::If {
                    condition: condition.clone(),
                    then_branch,
                    else_branch,
                };
            }
            _ => {}
        }
    }
    Some(Compound {
        statements,
        span: compound.span,
    })
}

/// Whether `compound` holds a `continue` that targets the loop around it.
/// Nested loops are not searched.
fn holds_continue(compound: &Compound) -> bool {
    compound
        .statements
        .iter()
        .any(|statement| match &statement.kind {
            StmtKind::Continue => true,
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => holds_continue(then_branch) || else_branch.as_ref().is_some_and(holds_continue),
            _ => false,
        })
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

/// Collects the variables `expression` reads into `read`; `false` if it holds
/// an `Unsupported` node.
fn variables_in(expression: &Expression, read: &mut HashSet<Identifier>) -> bool {
    match &expression.kind {
        ExprKind::Variable(name) => {
            read.insert(name.clone());
            true
        }
        ExprKind::Int(_) | ExprKind::String(_) => true,
        ExprKind::BinaryOp { lhs, rhs, .. } => variables_in(lhs, read) && variables_in(rhs, read),
        ExprKind::Call { args, .. } => args.iter().all(|arg| variables_in(arg, read)),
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

    /// `x` in the condition is the outer one; inside the body it would be the
    /// inner one.
    #[test]
    fn a_declaration_the_condition_reads_is_renamed() {
        assert_eq!(
            rewritten("int f(int x) { do { int x = g(); h(x); } while (x); return 0; }"),
            "int f(int x) {\n    \
                 while (1) {\n        \
                     int x_1 = g();\n        \
                     h(x_1);\n        \
                     if (x == 0) {\n            \
                         break;\n        \
                     }\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    /// The inner `x` is only in scope from its declaration on; an earlier
    /// `g(x)` still means the outer one.
    #[test]
    fn only_the_declarations_own_scope_is_renamed() {
        let out = rewritten("int f(int x) { do { g(x); int x = 1; h(x); } while (x); return 0; }");
        assert!(out.contains("g(x);"), "{out}");
        assert!(
            out.contains("int x_1 = 1;") && out.contains("h(x_1);"),
            "{out}"
        );
    }

    /// The exit test copied in front of the `continue` sits inside the `if`,
    /// where the inner `x` is visible.
    #[test]
    fn a_declaration_around_a_continue_is_renamed() {
        let out = rewritten(
            "int f(int x, int a) { do { if (a) { int x = 1; if (x) { continue; } } } while (x); return 0; }",
        );
        assert!(
            out.contains("int x_1 = 1;") && out.contains("if (x_1) {"),
            "{out}"
        );
        assert_eq!(out.matches("if (x == 0)").count(), 2, "{out}");
    }

    /// No exit test lands in that branch, so there is nothing to capture.
    #[test]
    fn a_declaration_in_a_branch_without_a_continue_is_left_alone() {
        let out = rewritten("int f(int x) { do { if (x) { int x = g(); } } while (x); return 0; }");
        assert!(out.contains("int x = g();"), "{out}");
    }

    #[test]
    fn declines_a_rename_when_the_function_hides_a_statement() {
        unchanged(
            "int f(int x) { switch (x) { case 1: g(x_1); } do { int x = g(); } while (x); return 0; }",
        );
    }

    #[test]
    fn a_fresh_name_avoids_every_name_in_use() {
        let out = rewritten(
            "int f(int x, int x_1) { do { int x = g(); h(x); } while (x < x_1); return 0; }",
        );
        assert!(out.contains("int x_2 = g();"), "{out}");
    }

    /// Two loops renaming the same name must not both be handed `x_1`: after
    /// the rewrite they share a block.
    #[test]
    fn fresh_names_are_not_reused_between_loops() {
        let out = rewritten(
            "int f(int x) { do { int x = g(); } while (x); do { int x = h(); } while (x); return 0; }",
        );
        assert!(
            out.contains("int x_1 = g();") && out.contains("int x_2 = h();"),
            "{out}"
        );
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
