//! Expressions and literals.

use treecparser::ast::{Kind, Node};
use treecparser::ops::UnOp;

use super::ops::binary_op;
use super::{label, span_of, ASTBuilder};
use crate::cast::{ExprKind, Expression, Identifier};

/// Whether `ty`, the type of a treecparser constant, names an integer type
/// (`int`, `unsigned long int`, ...) rather than a float, char or string.
fn is_integer_type(ty: &str) -> bool {
    ty.ends_with("int")
}

impl ASTBuilder {
    /// Parses an integer literal, honouring the C radix prefixes and the
    /// `u`/`l` suffixes. Returns `None` for anything that is not an integer
    /// this can represent exactly — floats, character constants, overflow —
    /// so the caller can mark it unsupported instead of silently reading it
    /// as `0`.
    ///
    /// The sign is applied before parsing so `-9223372036854775808` fits.
    pub(super) fn parse_integer(&self, text: &str, negative: bool) -> Option<i64> {
        let text = text.trim_end_matches(['u', 'U', 'l', 'L']);

        let (digits, radix) = match text.get(..2) {
            Some("0x") | Some("0X") => (&text[2..], 16),
            Some("0b") | Some("0B") => (&text[2..], 2),
            _ if text.len() > 1 && text.starts_with('0') && !text.contains(['.', 'e', 'E']) => {
                (&text[1..], 8)
            }
            _ => (text, 10),
        };

        let signed = if negative {
            format!("-{digits}")
        } else {
            digits.to_string()
        };
        i64::from_str_radix(&signed, radix).ok()
    }

    pub(super) fn build_expression(&self, node: &Node) -> Expression {
        let kind = self
            .build_expression_kind(node)
            .unwrap_or_else(|| ExprKind::Unsupported { kind: label(node) });
        Expression::new(kind, span_of(node))
    }

    /// `None` means "stage 1 cannot model this node", which the caller turns
    /// into [`ExprKind::Unsupported`]. Every `?` in here is a construct we do
    /// not handle yet, not an internal error.
    pub(super) fn build_expression_kind(&self, node: &Node) -> Option<ExprKind> {
        match &node.kind {
            Kind::Id { name } => Some(ExprKind::Variable(Identifier(name.clone()))),
            Kind::Constant { ty, value } if is_integer_type(ty) => {
                Some(ExprKind::Int(self.parse_integer(value, false)?))
            }
            // `-1` is a sign applied to the literal that starts right after it.
            // Anything further away is a real unary expression.
            Kind::UnaryOp {
                op: op @ (UnOp::Minus | UnOp::Plus),
                expr,
            } if matches!(&expr.kind, Kind::Constant { ty, .. } if is_integer_type(ty))
                && expr.span.start == node.span.start + 1 =>
            {
                let Kind::Constant { value, .. } = &expr.kind else {
                    return None;
                };
                Some(ExprKind::Int(
                    self.parse_integer(value, *op == UnOp::Minus)?,
                ))
            }
            Kind::BinaryOp { op, left, right } => Some(ExprKind::BinaryOp {
                op: binary_op(*op)?,
                lhs: Box::new(self.build_expression(left)),
                rhs: Box::new(self.build_expression(right)),
            }),
            Kind::FuncCall { name, args } => {
                // Calls through a pointer or a member (`f->cb(x)`) are not
                // modelled: the callee is an `Identifier`, not an expression.
                let Kind::Id { name: callee } = &name.kind else {
                    return None;
                };
                let args = match args.as_deref().map(|args| &args.kind) {
                    Some(Kind::ExprList { exprs }) => {
                        exprs.iter().map(|arg| self.build_expression(arg)).collect()
                    }
                    _ => Vec::new(),
                };
                Some(ExprKind::Call {
                    callee: Identifier(callee.clone()),
                    args,
                })
            }
            _ => None,
        }
    }
}
