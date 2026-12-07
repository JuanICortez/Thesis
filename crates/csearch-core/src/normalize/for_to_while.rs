//! `for (init; cond; step) body` → `init; while (cond) { body; step }`.

use std::collections::{HashMap, HashSet};

use super::rename::{
    fresh_name, is_readable, names_in, rename_compound, rename_expression, rename_statements,
};
use crate::cast::{
    Compound, ExprKind, Expression, Function, Identifier, ItemKind, Statement, StmtKind,
    TranslationUnit,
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
/// **2. `init` holds no `Unsupported` statement**, which could be a declaration
/// rule 3 cannot see.
///
/// **3. A name `init` declares is either declared nowhere else in the function,
/// or can be renamed.** A `for` declaration is scoped to the loop, but the
/// rewrite puts it in the enclosing block, so a second `int i` there — a
/// sibling loop's, an outer variable's, a parameter's — would be redeclared or
/// clobbered. The CAst has no scopes to tell those apart, so any repeat counts
/// as a clash, and the clashing declaration is renamed throughout the loop to a
/// fresh `i_1`, `i_2`, … (see [`super::rename`]). A rename that cannot be done
/// declines the loop. It cannot be done when the loop's own `init`, condition
/// or `step` holds an `Unsupported` node, which could mention the name; nor when
/// the function holds one anywhere, which could mention the fresh name. Each
/// rename leaves one fewer declaration of the old name, so of several sibling
/// `for (int i ..)` loops the last keeps `i`.
///
/// A missing condition (`for (;;)`) means *true*, so it becomes the literal
/// `1`; dropping it would invert the loop.
pub(super) fn for_to_while(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            let mut names = Names {
                declared: declared_names(function),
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
    /// How many times each name is declared, counting parameters, declarations
    /// and `for` initializers at every depth.
    declared: HashMap<Identifier, usize>,
    /// Every name in use, including the fresh ones already handed out.
    taken: HashSet<Identifier>,
    /// Whether the whole function is readable, so a fresh name cannot collide
    /// with one hidden in an `Unsupported` node.
    can_rename: bool,
}

fn declared_names(function: &Function) -> HashMap<Identifier, usize> {
    let mut counts = HashMap::new();
    for param in &function.params {
        *counts.entry(param.clone()).or_insert(0) += 1;
    }
    count_in_compound(&function.body, &mut counts);
    counts
}

pub(super) fn count_in_compound(compound: &Compound, counts: &mut HashMap<Identifier, usize>) {
    for statement in &compound.statements {
        match &statement.kind {
            StmtKind::Declaration { name, .. } => *counts.entry(name.clone()).or_insert(0) += 1,
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                count_in_compound(then_branch, counts);
                if let Some(else_branch) = else_branch {
                    count_in_compound(else_branch, counts);
                }
            }
            StmtKind::While { body, .. } | StmtKind::DoWhile { body, .. } => {
                count_in_compound(body, counts)
            }
            StmtKind::For { init, body, .. } => {
                for declaration in init {
                    if let StmtKind::Declaration { name, .. } = &declaration.kind {
                        *counts.entry(name.clone()).or_insert(0) += 1;
                    }
                }
                count_in_compound(body, counts);
            }
            _ => {}
        }
    }
}

/// Rewrites the loops nested in each statement, then the statement itself. A
/// rewritten `for` becomes several statements, so this builds a new list
/// rather than editing in place.
fn rewrite_compound(compound: &mut Compound, names: &mut Names) {
    let statements = std::mem::take(&mut compound.statements);
    for mut statement in statements {
        rewrite_nested(&mut statement, names);
        let span = statement.span;
        match statement.kind {
            StmtKind::For {
                init,
                condition,
                step,
                body,
            } => match prepare(&init, &condition, &step, &body, names) {
                Some((init, condition, step, mut body)) => {
                    compound.statements.extend(init);

                    step_before_continue(&mut body, &step);
                    body.statements.extend(step);
                    let condition =
                        condition.unwrap_or_else(|| Expression::new(ExprKind::Int(1), span));
                    compound
                        .statements
                        .push(Statement::new(StmtKind::While { condition, body }, span));
                }
                None => compound.statements.push(Statement::new(
                    StmtKind::For {
                        init,
                        condition,
                        step,
                        body,
                    },
                    span,
                )),
            },
            kind => compound.statements.push(Statement::new(kind, span)),
        }
    }
}

fn rewrite_nested(statement: &mut Statement, names: &mut Names) {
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
}

type Parts = (Vec<Statement>, Option<Expression>, Vec<Statement>, Compound);

/// The loop's clauses with every clashing declaration renamed, or `None` if the
/// loop must stay a `for`. Only commits to `names` when it succeeds.
fn prepare(
    init: &[Statement],
    condition: &Option<Expression>,
    step: &[Statement],
    body: &Compound,
    names: &mut Names,
) -> Option<Parts> {
    let init_is_readable = init
        .iter()
        .all(|statement| !matches!(statement.kind, StmtKind::Unsupported { .. }));
    if !init_is_readable || holds_unsupported(body) {
        return None;
    }

    let mut parts = (
        init.to_vec(),
        condition.clone(),
        step.to_vec(),
        body.clone(),
    );
    let mut taken = names.taken.clone();
    let mut renamed = Vec::new();

    for statement in init {
        let StmtKind::Declaration { name, .. } = &statement.kind else {
            continue;
        };
        if names.declared.get(name).copied() == Some(1) {
            continue;
        }
        if !names.can_rename {
            return None;
        }

        let fresh = fresh_name(name, &taken);
        let (init, condition, step, body) = &parts;
        parts = (
            rename_statements(init, name, &fresh)?,
            match condition {
                Some(condition) => Some(rename_expression(condition, name, &fresh)?),
                None => None,
            },
            rename_statements(step, name, &fresh)?,
            rename_compound(body, name, &fresh)?,
        );
        taken.insert(fresh);
        renamed.push(name.clone());
    }

    names.taken = taken;
    for name in renamed {
        if let Some(count) = names.declared.get_mut(&name) {
            *count -= 1;
        }
    }
    Some(parts)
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

    #[test]
    fn a_name_declared_elsewhere_is_renamed_throughout_the_loop() {
        assert_eq!(
            rewritten("int f(int i) { for (int i = 0; i < 3; i++) { g(i); } return i; }"),
            "int f(int i) {\n    \
                 int i_1 = 0;\n    \
                 while (i_1 < 3) {\n        \
                     g(i_1);\n        \
                     i_1++;\n    \
                 }\n    \
                 return i;\n\
             }\n",
        );
        let out =
            rewritten("int f(void) { int i = 9; for (int i = 0; i < 3; i++) { g(i); } return i; }");
        assert!(
            out.contains("int i = 9;") && out.contains("while (i_1 < 3)"),
            "{out}"
        );
        assert!(out.contains("return i;"), "{out}");
    }

    /// Each rename removes one declaration of the old name, so the last sibling
    /// finds itself alone and keeps it.
    #[test]
    fn of_sibling_loops_the_last_keeps_the_name() {
        assert_eq!(
            rewritten(
                "int f(void) { for (int i = 0; i < 3; i++) { g(i); } for (int i = 0; i < 3; i++) { h(i); } return 0; }",
            ),
            "int f(void) {\n    \
                 int i_1 = 0;\n    \
                 while (i_1 < 3) {\n        \
                     g(i_1);\n        \
                     i_1++;\n    \
                 }\n    \
                 int i = 0;\n    \
                 while (i < 3) {\n        \
                     h(i);\n        \
                     i++;\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    /// Two loops renaming the same name must not both be handed `i_1`: after
    /// the rewrite they share a block.
    #[test]
    fn fresh_names_are_not_reused_between_loops() {
        let out = rewritten(
            "int f(int i) { for (int i = 0; i < 3; i++) { g(i); } for (int i = 0; i < 3; i++) { h(i); } return i; }",
        );
        assert!(
            out.contains("int i_1 = 0;") && out.contains("int i_2 = 0;"),
            "{out}"
        );
    }

    #[test]
    fn a_fresh_name_avoids_every_name_in_use() {
        let out = rewritten(
            "int f(int i, int i_1) { for (int i = 0; i < i_1; i++) { g(i); } return i; }",
        );
        assert!(out.contains("int i_2 = 0;"), "{out}");
        assert!(out.contains("while (i_2 < i_1)"), "{out}");
    }

    /// The `step` copied in front of a `continue` is the renamed one.
    #[test]
    fn a_renamed_loop_still_gets_its_continue_guard() {
        let out = rewritten(
            "int f(int i) { for (int i = 0; i < 3; i++) { if (i) { continue; } } return i; }",
        );
        assert_eq!(out.matches("i_1++;").count(), 2, "{out}");
        assert!(!out.contains("i++;"), "{out}");
    }

    /// An inner declaration of the same name shadows, and keeps shadowing.
    #[test]
    fn a_shadowing_declaration_inside_the_body_is_renamed_with_it() {
        let out = rewritten(
            "int f(int i) { for (int i = 0; i < 3; i++) { int i = 5; g(i); } return i; }",
        );
        assert!(!out.contains("for"), "{out}");
        assert!(
            out.contains("int i_1 = 5;") && out.contains("g(i_1);"),
            "{out}"
        );
    }

    /// Nested loops are rewritten innermost first, so the inner one renames
    /// and the outer one finds its name unique.
    #[test]
    fn nested_loops_that_reuse_a_name_are_both_rewritten() {
        let out = rewritten(
            "int f(int n) { for (int i = 0; i < n; i++) { for (int i = 0; i < n; i++) { g(i); } } return 0; }",
        );
        assert!(!out.contains("for"), "{out}");
        assert!(
            out.contains("int i_1 = 0;") && out.contains("int i = 0;"),
            "{out}"
        );
    }

    /// The function's `switch` is opaque and may mention `i_1`, so no fresh
    /// name can be trusted.
    #[test]
    fn declines_a_rename_when_the_function_hides_a_statement() {
        unchanged(
            "int f(int i) { switch (i) { case 1: g(i_1); } for (int i = 0; i < 3; i++) { g(i); } return i; }",
        );
    }

    #[test]
    fn declines_a_rename_when_a_clause_hides_an_expression() {
        unchanged("int f(int i) { for (int i = 0; i ? 1 : 0; i++) { g(i); } return i; }");
        unchanged("int f(int i) { for (int i = 0; i < 3; i = i ? 1 : 0) { g(i); } return i; }");
    }

    /// Without a clash nothing is renamed, so an opaque clause is no obstacle.
    #[test]
    fn an_opaque_condition_is_fine_when_nothing_clashes() {
        let out = dump(&for_to_while(lower(
            "int f(int n) { for (int i = 0; n ? 1 : 0; i++) { g(i); } return 0; }",
        )));
        assert!(out.contains("While") && !out.contains("For"), "{out}");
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
    fn declining_an_inner_loop_does_not_stop_the_outer_one() {
        let out = dump(&for_to_while(lower(
            "int f(int n, int i) { for (; n; n--) { for (int i = 0; i ? 1 : 0; i++) { g(i); } } return 0; }",
        )));
        assert_eq!(out.matches("For").count(), 1, "{out}");
        assert_eq!(out.matches("While").count(), 1, "{out}");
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
