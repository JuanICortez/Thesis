//! Compiles C fragments into the printed patterns that `search_expr` and `search_statements` take.

mod error;
mod render;
mod wrap;

use slotted_egraphs::RecExpr;

use crate::lang::CSubset;
use render::render;
use wrap::lower_wrapped;

pub use error::PatternError;

#[cfg(test)]
mod tests;

/// A fragment compiled to printed S-expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledPattern {
    /// One entry for an expression, one per top-level statement for a statement list.
    pub items: Vec<String>,
    /// Pairs of (printed slot, source identifier) for every identifier the fragment used.
    pub binders: Vec<(String, String)>,
}

/// Compiles the C expression `fragment` into one printed pattern.
pub fn compile_expr_pattern(fragment: &str) -> Result<CompiledPattern, PatternError> {
    let (elements, binders) = lower_wrapped("int __pat() { return ", fragment, "; }")?;
    let [statement] = <[RecExpr<CSubset>; 1]>::try_from(elements)
        .map_err(|_| PatternError::WrongShape("expected one return statement".to_string()))?;
    let expr = match (&statement.node, <[RecExpr<CSubset>; 1]>::try_from(statement.children)) {
        (CSubset::Return(_), Ok([expr])) => expr,
        _ => return Err(PatternError::WrongShape("expected a return with a value".to_string())),
    };
    Ok(CompiledPattern {
        items: vec![expr.to_string()],
        binders,
    })
}

/// Compiles the C statement list `fragment` into one printed pattern per top-level statement.
pub fn compile_stmts_pattern(fragment: &str) -> Result<CompiledPattern, PatternError> {
    let (elements, binders) = lower_wrapped("void __pat() { ", fragment, " }")?;
    Ok(CompiledPattern {
        items: elements.iter().map(render).collect(),
        binders,
    })
}
