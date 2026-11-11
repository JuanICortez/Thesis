//! `i++` → `i = i + 1`.

use super::desugar_compound_assign::is_duplicable_lvalue;
use crate::cast::{Compound, ExprKind, Expression, ItemKind, Statement, StmtKind, TranslationUnit};

/// Rewrites an increment or decrement statement into a plain assignment.
///
/// **Soundness trap 1: LHS duplication**, exactly as in
/// [`desugar_compound_assign`](super::desugar_compound_assign). The rewrite is
/// guarded by the same [`is_duplicable_lvalue`], and a target that fails it is
/// left as it was.
///
/// **Soundness trap 2: value position.** `i = j++` is *not* `i = j = j + 1`:
/// the postfix form yields the old value. Stage 1 only models the statement
/// form, where the value is discarded and prefix and postfix agree, so
/// increments nested in an expression stay `Unsupported` and never reach here.
pub(super) fn desugar_incdec(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            desugar_in_compound(&mut function.body);
        }
    }
    unit
}

fn desugar_in_compound(compound: &mut Compound) {
    for statement in &mut compound.statements {
        desugar_in_statement(statement);
    }
}

fn desugar_in_statement(statement: &mut Statement) {
    let span = statement.span;
    match &mut statement.kind {
        StmtKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            desugar_in_compound(then_branch);
            if let Some(else_branch) = else_branch {
                desugar_in_compound(else_branch);
            }
        }
        StmtKind::While { body, .. } | StmtKind::DoWhile { body, .. } => desugar_in_compound(body),
        StmtKind::For {
            init, step, body, ..
        } => {
            init.iter_mut().for_each(desugar_in_statement);
            step.iter_mut().for_each(desugar_in_statement);
            desugar_in_compound(body);
        }
        StmtKind::IncDec { op, target } if is_duplicable_lvalue(target) => {
            // The synthesized `i + 1` and its `1` have no source text of their
            // own, so both take the range of the `i++` they came from.
            let rhs = Expression::new(
                ExprKind::BinaryOp {
                    op: op.to_binop(),
                    lhs: Box::new(target.clone()),
                    rhs: Box::new(Expression::new(ExprKind::Int(1), span)),
                },
                span,
            );
            let lhs = target.clone();
            statement.kind = StmtKind::Assign { lhs, rhs };
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;
    use crate::cast::{dump, print};

    fn desugared(src: &str) -> String {
        print(&desugar_incdec(lower(src))).expect("the corpus here is fully modelled")
    }

    #[test]
    fn increment_and_decrement_desugar_prefix_or_postfix() {
        assert_eq!(
            desugared("int f(int i) { i++; ++i; i--; --i; return i; }"),
            "int f(int i) {\n    \
                 i = i + 1;\n    \
                 i = i + 1;\n    \
                 i = i - 1;\n    \
                 i = i - 1;\n    \
                 return i;\n\
             }\n",
        );
    }

    #[test]
    fn rewrites_inside_branches_and_loops() {
        assert_eq!(
            desugared(
                "int f(int n) { while (n) { n--; } if (n) { n++; } else { --n; } return n; }"
            ),
            "int f(int n) {\n    \
                 while (n) {\n        \
                     n = n - 1;\n    \
                 }\n    \
                 if (n) {\n        \
                     n = n + 1;\n    \
                 } else {\n        \
                     n = n - 1;\n    \
                 }\n    \
                 return n;\n\
             }\n",
        );
    }

    /// `p->n` is `Unsupported`, so the pass cannot tell whether evaluating it
    /// twice is safe and has to decline.
    #[test]
    fn declines_when_the_target_is_not_a_bare_variable() {
        let before = lower("int f(int *p) { p->n++; return 0; }");
        let after = desugar_incdec(before.clone());

        assert_eq!(dump(&before), dump(&after));
        assert!(dump(&after).contains("IncDec Inc"), "{}", dump(&after));
    }

    /// An increment in value position is `Unsupported` in stage 1 and has no
    /// `IncDec` for the pass to find, so it comes through untouched.
    #[test]
    fn leaves_value_position_alone() {
        let before = lower("int f(void) { int i = 0; int j = i++; return j; }");
        let after = desugar_incdec(before.clone());
        assert_eq!(dump(&before), dump(&after));
    }

    #[test]
    fn the_synthesized_expression_spans_the_text_it_came_from() {
        let src = "int f(int a) { a++; }";
        let unit = desugar_incdec(lower(src));

        let function = unit.functions().next().expect("one function");
        match &function.body.statements[0].kind {
            StmtKind::Assign { rhs, .. } => {
                assert_eq!(&src[rhs.span.start..rhs.span.end], "a++")
            }
            other => panic!("expected Assign, got {other:?}"),
        }
    }
}
