//! `for (init; cond; step) body` → `init; while (cond) { body; step }`.

use crate::cast::{
    Compound, ExprKind, Expression, ItemKind, Statement, StmtKind, TranslationUnit,
};

/// Rewrites `for` loops into `while` loops so stage 3 sees one loop form.
///
/// **Soundness trap: `continue`.** In a real `for`, `continue` still runs `step`
/// before re-testing the condition; in the naive translation it jumps straight
/// to the condition, so a loop that terminated now runs forever. Each
/// `continue` that targets the loop therefore becomes `step; continue;`, which
/// does what the `for` did: every path runs `step` exactly once. A `continue`
/// inside a nested loop targets that loop and is left alone.
///
/// A loop is rewritten only when all of these hold, and is otherwise left as
/// it was:
///
/// **1. The body holds no `Unsupported` statement.** An unmodelled statement is
/// opaque and may hide a `continue` that targets this loop — `switch (x) {
/// case 1: continue; }` is `Unsupported` and discards it, so it cannot be given
/// its `step` — or a label a `goto` jumps to. Declining is the only sound
/// answer to a body that cannot be read.
///
/// **2. `init` holds no `Unsupported` statement**, which could hide a
/// declaration or a side effect the rewrite would reorder.
///
/// A `for` declaration is scoped to the loop, but the rewrite puts it in the
/// enclosing block, so a second `int i` there is redeclared. That is accepted:
/// the CAst has no scopes, and stage 3 binds names with `MultiBind`, so only the
/// printed C is affected. See "meaning over soundness" in the plan.
///
/// A missing condition (`for (;;)`) means *true*, so it becomes the literal
/// `1`; dropping it would invert the loop.
pub(super) fn for_to_while(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            rewrite_compound(&mut function.body);
        }
    }
    unit
}

/// Rewrites the loops nested in each statement, then the statement itself. A
/// rewritten `for` becomes several statements, so this builds a new list
/// rather than editing in place.
fn rewrite_compound(compound: &mut Compound) {
    let statements = std::mem::take(&mut compound.statements);
    for mut statement in statements {
        rewrite_nested(&mut statement);
        let span = statement.span;
        match statement.kind {
            StmtKind::For {
                init,
                condition,
                step,
                body,
            } => {
                if can_rewrite(&init, &body) {
                    let mut body = body;
                    compound.statements.extend(init);

                    step_before_continue(&mut body, &step);
                    body.statements.extend(step);
                    let condition =
                        condition.unwrap_or_else(|| Expression::new(ExprKind::Int(1), span));
                    compound
                        .statements
                        .push(Statement::new(StmtKind::While { condition, body }, span));
                } else {
                    compound.statements.push(Statement::new(
                        StmtKind::For {
                            init,
                            condition,
                            step,
                            body,
                        },
                        span,
                    ));
                }
            }
            kind => compound.statements.push(Statement::new(kind, span)),
        }
    }
}

fn rewrite_nested(statement: &mut Statement) {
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
}

/// Whether the loop can be rewritten: nothing in `init` or the body is opaque.
fn can_rewrite(init: &[Statement], body: &Compound) -> bool {
    let init_is_readable = init
        .iter()
        .all(|statement| !matches!(statement.kind, StmtKind::Unsupported { .. }));
    init_is_readable && !holds_unsupported(body)
}

pub(super) fn holds_unsupported(compound: &Compound) -> bool {
    compound
        .statements
        .iter()
        .any(|statement| match &statement.kind {
            StmtKind::Unsupported { .. } => true,
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                holds_unsupported(then_branch)
                    || else_branch.as_ref().is_some_and(holds_unsupported)
            }
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => holds_unsupported(body),
            _ => false,
        })
}

/// Prefixes every `continue` that targets the loop whose body this is with a
/// copy of `step`. Nested loops are not searched: a `continue` in one of them
/// targets that loop.
fn step_before_continue(compound: &mut Compound, step: &[Statement]) {
    let statements = std::mem::take(&mut compound.statements);
    for mut statement in statements {
        match &mut statement.kind {
            StmtKind::Continue => compound.statements.extend(step.iter().cloned()),
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                step_before_continue(then_branch, step);
                if let Some(else_branch) = else_branch {
                    step_before_continue(else_branch, step);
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
        print(&for_to_while(lower(src))).expect("the corpus here is fully modelled")
    }

    fn unchanged(src: &str) {
        let before = lower(src);
        let after = for_to_while(before.clone());
        assert_eq!(dump(&before), dump(&after), "{src}");
    }

    #[test]
    fn a_for_becomes_init_then_a_while_with_the_step_last() {
        assert_eq!(
            rewritten("int f(int n) { for (int i = 0; i < n; i++) { g(i); } return 0; }"),
            "int f(int n) {\n    \
                 int i = 0;\n    \
                 while (i < n) {\n        \
                     g(i);\n        \
                     i++;\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    /// An omitted condition means *true*; carrying the `None` over would drop it.
    #[test]
    fn a_missing_condition_becomes_one() {
        assert_eq!(
            rewritten("int f(void) { for (;;) { g(); } return 0; }"),
            "int f(void) {\n    \
                 while (1) {\n        \
                     g();\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    #[test]
    fn comma_clauses_keep_their_order() {
        assert_eq!(
            rewritten("int f(int n) { for (int i = 0, j = n; i < j; i++, j--) { } return 0; }"),
            "int f(int n) {\n    \
                 int i = 0;\n    \
                 int j = n;\n    \
                 while (i < j) {\n        \
                     i++;\n        \
                     j--;\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    #[test]
    fn nested_and_enclosed_loops_are_rewritten() {
        assert_eq!(
            rewritten(
                "int f(int n) { if (n) { for (int i = 0; i < n; i++) { for (int j = 0; j < i; j++) { g(j); } } } return 0; }"
            ),
            "int f(int n) {\n    \
                 if (n) {\n        \
                     int i = 0;\n        \
                     while (i < n) {\n            \
                         int j = 0;\n            \
                         while (j < i) {\n                \
                             g(j);\n                \
                             j++;\n            \
                         }\n            \
                         i++;\n        \
                     }\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    /// The trap: `continue` must still run `step`.
    #[test]
    fn a_continue_gets_the_step_before_it() {
        assert_eq!(
            rewritten("int f(int n) { for (; n; n--) { if (n) { continue; } g(n); } return 0; }"),
            "int f(int n) {\n    \
                 while (n) {\n        \
                     if (n) {\n            \
                         n--;\n            \
                         continue;\n        \
                     }\n        \
                     g(n);\n        \
                     n--;\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    #[test]
    fn every_continue_is_covered_including_else_branches_and_comma_steps() {
        let out = rewritten(
            "int f(int i, int j) { for (; i < j; i++, j--) { if (i) { continue; } else { continue; } } return 0; }",
        );
        assert_eq!(out.matches("i++;\n").count(), 3, "{out}");
        assert_eq!(out.matches("j--;\n").count(), 3, "{out}");
        assert_eq!(out.matches("continue;").count(), 2, "{out}");
    }

    /// The `continue` targets the inner `while`, which re-tests its own
    /// condition; the outer `for`'s step must not be copied in front of it.
    #[test]
    fn a_continue_for_a_nested_loop_is_left_alone() {
        let out =
            rewritten("int f(int n) { for (; n; n--) { while (n) { continue; } } return 0; }");
        assert_eq!(out.matches("n--;").count(), 1, "{out}");
    }

    /// `break` skips `step` in both forms, so it needs no guard.
    #[test]
    fn a_break_does_not_block_the_rewrite() {
        let out = rewritten("int f(int n) { for (; n; n--) { if (n) { break; } } return 0; }");
        assert!(out.contains("while (n)"), "{out}");
    }

    /// `switch` is `Unsupported` and swallows a `continue` aimed at this loop.
    #[test]
    fn declines_when_the_body_hides_a_statement() {
        unchanged("int f(int n) { for (; n; n--) { switch (n) { case 1: continue; } } return 0; }");
    }

    /// Redeclaring `i` is accepted: stage 3 binds names, so only the printed C
    /// differs. Both loops are rewritten and neither is renamed.
    #[test]
    fn sibling_loops_that_reuse_a_name_are_both_rewritten_unrenamed() {
        let out = rewritten(
            "int f(void) { for (int i = 0; i < 3; i++) { g(i); } for (int i = 0; i < 3; i++) { h(i); } return 0; }",
        );
        assert!(!out.contains("for"), "{out}");
        assert_eq!(out.matches("int i = 0;").count(), 2, "{out}");
        assert!(!out.contains("i_1"), "{out}");
    }

    /// Assigning to an existing variable declares nothing, so there is no clash.
    #[test]
    fn an_init_that_declares_nothing_always_rewrites() {
        let out = rewritten(
            "int f(int i) { for (i = 0; i < 3; i++) { g(i); } for (i = 0; i < 3; i++) { g(i); } return 0; }",
        );
        assert!(!out.contains("for"), "{out}");
    }

    #[test]
    fn the_synthesized_condition_spans_the_loop_it_came_from() {
        let src = "int f(void) { for (;;) { } }";
        let unit = for_to_while(lower(src));
        let function = unit.functions().next().expect("one function");
        match &function.body.statements[0].kind {
            StmtKind::While { condition, .. } => {
                assert_eq!(
                    &src[condition.span.start..condition.span.end],
                    "for (;;) { }"
                )
            }
            other => panic!("expected While, got {other:?}"),
        }
    }
}
