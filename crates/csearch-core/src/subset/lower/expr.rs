//! Lowering of CAst expressions into `CSubset` nodes.

use slotted_egraphs::Symbol;

use super::build::{assemble, placeholder, Lowered, Names};
use super::UnsupportedError;
use crate::cast::{BinOp, ExprKind, Expression};
use crate::lang::CSubset;
use crate::span::Span;

fn binary(op: &BinOp, lhs: Lowered, rhs: Lowered, span: Span) -> Lowered {
    let (l, r) = (placeholder(), placeholder());
    let node = match op {
        BinOp::Add => CSubset::Add(l, r),
        BinOp::Sub => CSubset::Sub(l, r),
        BinOp::Mul => CSubset::Mul(l, r),
        BinOp::Div => CSubset::Div(l, r),
        BinOp::Mod => CSubset::Mod(l, r),
        BinOp::Shl => CSubset::Shl(l, r),
        BinOp::Shr => CSubset::Shr(l, r),
        BinOp::Lt => CSubset::Lt(l, r),
        BinOp::Gt => CSubset::Gt(l, r),
        BinOp::Le => CSubset::Le(l, r),
        BinOp::Ge => CSubset::Ge(l, r),
        BinOp::Eq => CSubset::Eq(l, r),
        BinOp::Ne => CSubset::Ne(l, r),
        BinOp::And => CSubset::And(l, r),
        BinOp::Or => CSubset::Or(l, r),
    };
    assemble(node, span, vec![lhs, rhs])
}

/// Lowers an expression into `CSubset` nodes, binding its names through `names`.
pub(in crate::subset) fn lower_expression(
    expression: &Expression,
    names: &mut Names,
) -> Result<Lowered, UnsupportedError> {
    let span = expression.span;
    match &expression.kind {
        ExprKind::Variable(name) => Ok(assemble(CSubset::Var(names.slot(name)), span, vec![])),
        ExprKind::Int(n) => Ok(assemble(CSubset::Num(*n), span, vec![])),
        ExprKind::String(s) => Ok(assemble(
            CSubset::Str(Symbol::from(s.as_str())),
            span,
            vec![],
        )),
        ExprKind::BinaryOp { op, lhs, rhs } => {
            let lhs = lower_expression(lhs, names)?;
            let rhs = lower_expression(rhs, names)?;
            Ok(binary(op, lhs, rhs, span))
        }
        ExprKind::Call { callee, args } => {
            let args = args
                .iter()
                .map(|arg| lower_expression(arg, names))
                .collect::<Result<Vec<Lowered>, UnsupportedError>>()?;
            let node = CSubset::Call(
                Symbol::from(callee.0.as_str()),
                vec![placeholder(); args.len()],
            );
            Ok(assemble(node, span, args))
        }
        ExprKind::AddrOf(inner) => {
            let inner = lower_expression(inner, names)?;
            Ok(assemble(CSubset::Addr(placeholder()), span, vec![inner]))
        }
        ExprKind::Deref(inner) => {
            let inner = lower_expression(inner, names)?;
            Ok(assemble(CSubset::Deref(placeholder()), span, vec![inner]))
        }
        ExprKind::Neg(inner) => {
            let inner = lower_expression(inner, names)?;
            Ok(assemble(CSubset::Neg(placeholder()), span, vec![inner]))
        }
        ExprKind::Ternary { condition, if_true, if_false } => {
            let parts = [condition, if_true, if_false]
                .map(|part| lower_expression(part, names))
                .into_iter()
                .collect::<Result<Vec<Lowered>, UnsupportedError>>()?;
            let node = CSubset::Ternary(placeholder(), placeholder(), placeholder());
            Ok(assemble(node, span, parts))
        }
        ExprKind::Not(inner) => {
            let inner = lower_expression(inner, names)?;
            Ok(assemble(CSubset::Not(placeholder()), span, vec![inner]))
        }
        ExprKind::Unsupported { kind } => Err(UnsupportedError {
            kind: kind.clone(),
            span,
        }),
    }
}
