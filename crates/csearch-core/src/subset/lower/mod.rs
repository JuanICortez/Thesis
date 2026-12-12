//! Stage-3 lowering: a normalized CAst function into a `RecExpr<CSubset>` and a
//! `SpanTree` with the same shape.

mod build;
mod expr;
mod stmt;
mod unit;

use crate::span::Span;

#[cfg(test)]
pub(super) use build::Names;
pub(super) use build::{assemble, placeholder, Lowered};
#[cfg(test)]
pub(super) use expr::lower_expression;
pub use stmt::{lower_function, lower_function_named};
pub use unit::{lower_translation_unit, LoweredUnit, Skipped};

/// A construct the subset has no node for, with the span it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedError {
    pub kind: String,
    pub span: Span,
}
