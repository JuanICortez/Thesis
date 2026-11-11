//! `a += b` → `a = a + b`.

use crate::cast::{Compound, ExprKind, Expression, ItemKind, Statement, StmtKind, TranslationUnit};
use crate::span::Span;

/// Rewrites compound assignment into plain assignment.
///
/// **Soundness trap: this duplicates the LHS.** C evaluates `E1 op= E2` with
/// `E1` evaluated *once*; `E1 = E1 op E2` evaluates it twice. Where that
/// difference is observable — `arr[i++] += 1` incrementing `i` twice — the two
/// are different programs. So the rewrite is guarded by
/// [`is_duplicable_lvalue`], and a compound assignment that fails the guard is
/// left exactly as it was. Declining is always sound; rewriting wrongly is not.
///
/// Note what the guard is *not* protecting against. `a += g()` where `g`
/// modifies `a` is already unsequenced in C, and desugaring it changes nothing:
/// `a = a + g()` has the same unsequenced read and write of `a` that `a += g()`
/// does. The trap is the *lvalue expression* having a side effect, not the
/// right-hand side.
///
/// Grouping is the other thing to get right, and it is handled by construction:
/// the whole of `rhs` becomes one operand of the new node, so `a *= b + 1`
/// builds `Mul(a, Add(b, 1))` and prints as `a = a * (b + 1)`. Splicing the
/// operator in textually would have produced `a * b + 1`.
pub(super) fn desugar_compound_assign(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            desugar_in_compound(&mut function.body);
        }
    }
    unit
}

/// A compound assignment is a *statement*, never a sub-expression, so this walk
/// only has to reach into the compounds an `if` or a `while` holds — there is
/// no expression traversal to write.
fn desugar_in_compound(compound: &mut Compound) {
    for statement in &mut compound.statements {
        desugar_in_statement(statement);
    }
}

fn desugar_in_statement(statement: &mut Statement) {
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
        StmtKind::CompoundAssign { lhs, .. } if is_duplicable_lvalue(lhs) => {
            // Taken by value to move `lhs` and `rhs` into the new node rather
            // than cloning both. The guard above already ran, so the `_` arm
            // here is unreachable and only exists to satisfy the match.
            let StmtKind::CompoundAssign { op, lhs, rhs } =
                std::mem::replace(&mut statement.kind, StmtKind::Return(None))
            else {
                unreachable!("guarded by the match arm above")
            };

            // The synthesized `BinaryOp` has no source text of its own, so it
            // takes the range that produced it: `a += 1` without the semicolon.
            // The duplicated `lhs` keeps its original span, which is honest —
            // both copies really do come from that one occurrence of `a`.
            let span = Span::new(lhs.span.start, rhs.span.end);
            statement.kind = StmtKind::Assign {
                lhs: lhs.clone(),
                rhs: Expression::new(
                    ExprKind::BinaryOp {
                        op: op.to_binop(),
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                    },
                    span,
                ),
            };
        }
        _ => {}
    }
}

/// Whether evaluating this lvalue twice is the same as evaluating it once.
///
/// Only a bare variable qualifies. Naming a variable computes an address and
/// reads it; nothing about that is observable twice. Every other expression is
/// declined, which today is the honest answer for all of them: the only other
/// lvalue forms C has — `arr[i]`, `p->f`, `*p` — are still `Unsupported` in
/// stage 1, so they arrive here as opaque nodes whose contents this pass cannot
/// inspect for side effects.
///
/// When those forms are modelled, this is the function to widen, and the
/// question it has to answer is about the *subexpressions*: `arr[i]` is
/// duplicable, `arr[i++]` is not.
pub(super) fn is_duplicable_lvalue(expression: &Expression) -> bool {
    matches!(expression.kind, ExprKind::Variable(_))
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;
    use crate::cast::{dump, print};

    /// Runs the pass and prints the result, so the assertions read as C.
    fn desugared(src: &str) -> String {
        let unit = desugar_compound_assign(lower(src));
        print(&unit).expect("the corpus here is fully modelled")
    }

    #[test]
    fn every_operator_desugars() {
        assert_eq!(
            desugared("int f(int a, int b) { a += b; a -= b; a *= b; a /= b; return a; }"),
            "int f(int a, int b) {\n    \
                 a = a + b;\n    \
                 a = a - b;\n    \
                 a = a * b;\n    \
                 a = a / b;\n    \
                 return a;\n\
             }\n",
        );
    }

    /// The whole right-hand side becomes one operand. Without that, `a *= b + 1`
    /// would desugar to `a = a * b + 1` — a different program that still prints
    /// as valid C.
    #[test]
    fn the_right_hand_side_is_grouped_as_a_whole() {
        assert_eq!(
            desugared("int f(int a, int b) { a *= b + 1; return a; }"),
            "int f(int a, int b) {\n    a = a * (b + 1);\n    return a;\n}\n",
        );
        assert_eq!(
            desugared("int f(int a, int b) { a -= b - 1; return a; }"),
            "int f(int a, int b) {\n    a = a - (b - 1);\n    return a;\n}\n",
        );
        // Parenthesized even though `+` is associative and the two forms agree
        // arithmetically: `a + b * 2 + 1` re-parses as `Add(Add(a, ..), 1)`,
        // which is a different *tree*, and tree fidelity is what the printer
        // owes the round-trip property.
        assert_eq!(
            desugared("int f(int a, int b) { a += b * 2 + 1; return a; }"),
            "int f(int a, int b) {\n    a = a + (b * 2 + 1);\n    return a;\n}\n",
        );
    }

    /// A branch and a loop body are ordinary statement lists, and the pass has
    /// to recurse into both — a compound assignment reaching stage 3 unrewritten
    /// because it sat inside an `if` would be a silent gap.
    #[test]
    fn rewrites_inside_branches_and_loops() {
        assert_eq!(
            desugared("int f(int n) { while (n) { n -= 1; } if (n) { n += 2; } else { n *= 3; } return n; }"),
            "int f(int n) {\n    \
                 while (n) {\n        \
                     n = n - 1;\n    \
                 }\n    \
                 if (n) {\n        \
                     n = n + 2;\n    \
                 } else {\n        \
                     n = n * 3;\n    \
                 }\n    \
                 return n;\n\
             }\n",
        );
    }

    /// The soundness trap. `arr[i++]` is `Unsupported` in stage 1, so the pass
    /// cannot see whether duplicating it is safe — and it is not: `i` would be
    /// incremented twice. Declining leaves the node exactly as it was.
    #[test]
    fn declines_when_the_lvalue_is_not_a_bare_variable() {
        let before = lower("int f(int *arr) { int i = 0; arr[i++] += 1; return i; }");
        let after = desugar_compound_assign(before.clone());

        assert_eq!(dump(&before), dump(&after));
        assert!(
            dump(&after).contains("CompoundAssign Add"),
            "the node should still be there:\n{}",
            dump(&after)
        );
    }

    /// A tree with nothing to rewrite comes through untouched, including the
    /// `Unsupported` nodes a pass must tolerate rather than choke on.
    #[test]
    fn leaves_everything_else_alone() {
        for src in [
            "",
            "int f(void) { int a = 1; a = a + 1; return a; }",
            "typedef int myint; int f(void) { goto end; }",
        ] {
            let before = lower(src);
            let after = desugar_compound_assign(before.clone());
            assert_eq!(dump(&before), dump(&after), "changed:\n{src}");
        }
    }

    /// Spans are not part of `dump` equality, so they need their own check: the
    /// synthesized `a + 1` claims the source range of the `a += 1` it came from,
    /// rather than an empty or borrowed-from-elsewhere span.
    #[test]
    fn the_synthesized_expression_spans_the_text_it_came_from() {
        let src = "int f(int a) { a += 1; }";
        let unit = desugar_compound_assign(lower(src));

        let function = unit.functions().next().expect("one function");
        match &function.body.statements[0].kind {
            StmtKind::Assign { rhs, .. } => {
                assert_eq!(&src[rhs.span.start..rhs.span.end], "a += 1")
            }
            other => panic!("expected Assign, got {other:?}"),
        }
    }
}
