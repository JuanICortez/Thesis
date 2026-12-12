//! Compiles C fragments into the printed patterns that `search_expr` and `search_statements` take.

use std::fmt;

use slotted_egraphs::{EGraph, RecExpr};

use crate::analysis::CAnalysis;
use crate::cast::ItemKind;
use crate::lang::CSubset;
use crate::normalize::normalize;
use crate::subset::lower_function_named;
use crate::translate::build_translation_unit;

/// A fragment compiled to printed S-expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledPattern {
    /// One entry for an expression, one per top-level statement for a statement list.
    pub items: Vec<String>,
    /// Pairs of (printed slot, source identifier) for every identifier the fragment used.
    pub binders: Vec<(String, String)>,
    /// The value of an expression fragment that uses no identifiers and folds to an integer.
    pub constant: Option<i64>,
}

/// Why a fragment could not be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    /// The wrapped source was not exactly one function.
    NotOneFunction,
    /// The wrapped function could not be lowered; holds the reason.
    Unlowerable(String),
    /// The lowered function did not have the shape the wrapper promises.
    WrongShape(String),
    /// A statement fragment contained a compound statement; holds its node name.
    Compound(String),
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatternError::NotOneFunction => write!(f, "the fragment is not a single expression or statement list"),
            PatternError::Unlowerable(reason) => write!(f, "the fragment cannot be lowered: {reason}"),
            PatternError::WrongShape(reason) => write!(f, "the fragment has an unexpected shape: {reason}"),
            PatternError::Compound(kind) => write!(f, "compound statements are not supported yet: {kind}"),
        }
    }
}

/// Translates, normalizes and lowers `source`, which must hold one function, and returns its body elements and binders.
fn lower_wrapped(source: &str) -> Result<(Vec<RecExpr<CSubset>>, Vec<(String, String)>), PatternError> {
    let unit = normalize(build_translation_unit(source));
    let function = match unit.items.as_slice() {
        [item] => match &item.kind {
            ItemKind::Function(function) => function,
            _ => return Err(PatternError::NotOneFunction),
        },
        _ => return Err(PatternError::NotOneFunction),
    };
    let ((lowered, _spans), binders) =
        lower_function_named(function).map_err(|error| PatternError::Unlowerable(format!("{error:?}")))?;
    let body = lowered
        .children
        .into_iter()
        .next()
        .filter(|body| matches!(body.node, CSubset::Body(_)))
        .ok_or_else(|| PatternError::WrongShape("the function has no body".to_string()))?;
    let binders = binders
        .into_iter()
        .map(|(slot, name)| (slot.to_string(), name.0))
        .collect();
    Ok((body.children, binders))
}

/// Evaluates `expr` with the analysis' constant folding, in a scratch e-graph.
fn evaluate(expr: &RecExpr<CSubset>) -> Option<i64> {
    let mut egraph = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
    let id = egraph.add_expr(expr.clone());
    egraph.analysis_data(id.id).0
}

/// Compiles the C expression `fragment` into one printed pattern.
pub fn compile_expr_pattern(fragment: &str) -> Result<CompiledPattern, PatternError> {
    let (elements, binders) = lower_wrapped(&format!("int __pat() {{ return {fragment}; }}"))?;
    let [statement] = <[RecExpr<CSubset>; 1]>::try_from(elements)
        .map_err(|_| PatternError::WrongShape("expected one return statement".to_string()))?;
    let expr = match (&statement.node, <[RecExpr<CSubset>; 1]>::try_from(statement.children)) {
        (CSubset::Return(_), Ok([expr])) => expr,
        _ => return Err(PatternError::WrongShape("expected a return with a value".to_string())),
    };
    let constant = if binders.is_empty() { evaluate(&expr) } else { None };
    Ok(CompiledPattern {
        items: vec![expr.to_string()],
        binders,
        constant,
    })
}

/// Names the compound statements a statement fragment may not contain, `None` for any other node.
fn compound_name(node: &CSubset) -> Option<&'static str> {
    match node {
        CSubset::If(..) => Some("if"),
        CSubset::While(..) => Some("while"),
        CSubset::Body(_) => Some("block"),
        _ => None,
    }
}

/// Compiles the C statement list `fragment` into one printed pattern per top-level statement.
pub fn compile_stmts_pattern(fragment: &str) -> Result<CompiledPattern, PatternError> {
    let (elements, binders) = lower_wrapped(&format!("void __pat() {{ {fragment} }}"))?;
    if let Some(name) = elements.iter().find_map(|element| compound_name(&element.node)) {
        return Err(PatternError::Compound(name.to_string()));
    }
    Ok(CompiledPattern {
        items: elements.iter().map(ToString::to_string).collect(),
        binders,
        constant: None,
    })
}

#[cfg(test)]
mod tests;
