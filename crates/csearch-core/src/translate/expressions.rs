//! Expressions and literals.

use std::iter::Peekable;
use std::str::Chars;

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

fn simple_escape(c: char) -> Option<char> {
    let char = match c {
        c @ ('\\' | '"' | '\'' | '?') => c,
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        'a' => '\x07',
        'b' => '\x08',
        'f' => '\x0c',
        'v' => '\x0b',
        _ => return None,
    };

    Some(char)
}

/// Decodes an octal (`\101`, up to 3 digits) or hex (`\x41`, any number of
/// digits) escape whose first character after the backslash is `first`.
/// Only ASCII values are accepted: above that the escape is a byte, not a char.
fn numeric_escape(first: char, rest: &mut Peekable<Chars>) -> Option<char> {
    let (radix, mut value, mut digits, max_digits) = match first {
        'x' => (16, 0, 0, usize::MAX),
        d @ '0'..='7' => (8, d.to_digit(8)?, 1, 3),
        _ => return None,
    };
    while digits < max_digits {
        let Some(digit) = rest.next_if(|c| c.is_digit(radix)) else {
            break;
        };
        value = value * radix + digit.to_digit(radix)?;
        if value > 0x7f {
            return None;
        }
        digits += 1;
    }
    if digits == 0 {
        return None;
    }
    char::from_u32(value)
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

    /// Decodes the source text of a string literal (quotes and escapes
    /// included) into the characters it denotes.
    /// Returns `None` for anything that cannot be decoded exactly.
    pub(super) fn parse_string(&self, text: &str) -> Option<String> {
        let unquoted = text.strip_prefix('"')?.strip_suffix('"')?;
        let mut result = String::new();
        let mut characters = unquoted.chars().peekable();
        while let Some(ch) = characters.next() {
            if ch == '\\' {
                let escaped_char = characters.next()?;
                let decoded = simple_escape(escaped_char)
                    .or_else(|| numeric_escape(escaped_char, &mut characters))?;
                result.push(decoded);
            } else {
                result.push(ch);
            }
        }
        Some(result)
    }

    /// Decodes the source text of a character constant (quotes and escape
    /// included) into its integer value. Returns `None` for prefixed,
    /// multi-character and non-ASCII constants.
    pub(super) fn parse_char(&self, text: &str) -> Option<i64> {
        let unquoted = text.strip_prefix('\'')?.strip_suffix('\'')?;
        let mut characters = unquoted.chars().peekable();
        let first = characters.next()?;
        let decoded = if first == '\\' {
            let escaped_char = characters.next()?;
            simple_escape(escaped_char).or_else(|| numeric_escape(escaped_char, &mut characters))?
        } else {
            first
        };
        if characters.next().is_some() || !decoded.is_ascii() {
            return None;
        }
        Some(i64::from(u32::from(decoded)))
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
            // `'a'` has type `int` in C: it is one more spelling of 97.
            Kind::Constant { ty, value } if ty == "char" => {
                Some(ExprKind::Int(self.parse_char(value)?))
            }
            Kind::Constant { ty, value } if ty == "string" => {
                Some(ExprKind::String(self.parse_string(value)?))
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
            // `+e` is `e`: the sign changes nothing.
            Kind::UnaryOp { op: UnOp::Plus, expr } => Some(self.build_expression(expr).kind),
            Kind::UnaryOp { op: UnOp::Minus, expr } => {
                Some(ExprKind::Neg(Box::new(self.build_expression(expr))))
            }
            Kind::UnaryOp { op: UnOp::Not, expr } => {
                Some(ExprKind::Not(Box::new(self.build_expression(expr))))
            }
            Kind::TernaryOp { cond, iftrue, iffalse } => Some(ExprKind::Ternary {
                condition: Box::new(self.build_expression(cond)),
                if_true: Box::new(self.build_expression(iftrue)),
                if_false: Box::new(self.build_expression(iffalse)),
            }),
            Kind::UnaryOp { op: UnOp::Deref, expr } => {
                Some(ExprKind::Deref(Box::new(self.build_expression(expr))))
            }
            // Only the address of a variable or of a dereference is modelled.
            Kind::UnaryOp { op: UnOp::AddrOf, expr }
                if matches!(&expr.kind, Kind::Id { .. } | Kind::UnaryOp { op: UnOp::Deref, .. }) =>
            {
                Some(ExprKind::AddrOf(Box::new(self.build_expression(expr))))
            }
            Kind::UnaryOp { op: UnOp::AddrOf, .. } => Some(ExprKind::Unsupported {
                kind: "AddrOf".to_string(),
            }),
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
