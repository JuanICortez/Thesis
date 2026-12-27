//! Traversals over a function body and its expressions.
use super::{BinOp, Compound, ExprKind, Expression, Statement, StmtKind};

/// Calls `f` on every statement in `compound`, at any depth, children before parents.
/// This includes the statements in a `for`'s `init` and `step`.
pub(crate) fn for_each_statement_mut(compound: &mut Compound, f: &mut impl FnMut(&mut Statement)) {
    let statements = std::mem::take(&mut compound.statements);

    for mut statement in statements {
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                for_each_statement_mut(then_branch, f);
                if let Some(else_compound) = else_branch {
                    for_each_statement_mut(else_compound, f);
                }
            }
            StmtKind::While { body, .. } | StmtKind::DoWhile { body, .. } => {
                for_each_statement_mut(body, f)
            }
            StmtKind::For {
                init, step, body, ..
            } => {
                init.iter_mut().for_each(&mut *f);
                step.iter_mut().for_each(&mut *f);
                for_each_statement_mut(body, f);
            }
            _ => {}
        }
        f(&mut statement);
        compound.statements.push(statement);
    }
}

/// The operands of a chain of `+` and `-`, left to right; any other expression is one leaf.
pub(crate) fn leaves(expression: &Expression) -> Vec<&Expression> {
    match &expression.kind {
        ExprKind::BinaryOp {
            op: BinOp::Add | BinOp::Sub,
            lhs,
            rhs,
        } => {
            let mut all = leaves(lhs);
            all.extend(leaves(rhs));
            all
        }
        _ => vec![expression],
    }
}
