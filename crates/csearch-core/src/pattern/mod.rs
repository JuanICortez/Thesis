//! Compiles C fragments into the printed patterns that `search_expr` and `search_statements` take.

use std::fmt;

use slotted_egraphs::{EGraph, RecExpr};
use treecparser::{parse, Mode};

use crate::analysis::CAnalysis;
use crate::cast::ItemKind;
use crate::lang::CSubset;
use crate::normalize::normalize;
use crate::span::Span;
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
    /// The fragment is not valid C; holds the parser's message and its offset in the fragment.
    Syntax(String),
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
            PatternError::Syntax(reason) => write!(f, "the fragment is not valid C: {reason}"),
            PatternError::NotOneFunction => write!(f, "the fragment is not a single expression or statement list"),
            PatternError::Unlowerable(reason) => write!(f, "the fragment cannot be lowered: {reason}"),
            PatternError::WrongShape(reason) => write!(f, "the fragment has an unexpected shape: {reason}"),
            PatternError::Compound(kind) => write!(f, "compound statements are not supported yet: {kind}"),
        }
    }
}

/// Rewrites a span of `prefix + fragment + suffix` as `start..end` offsets inside `fragment`.
fn within(span: Span, prefix: &str, fragment: &str) -> String {
    let shift = |offset: usize| offset.saturating_sub(prefix.len()).min(fragment.len());
    format!("{}..{}", shift(span.start), shift(span.end))
}

/// Wraps `fragment` between `prefix` and `suffix` into one function, then translates, normalizes and lowers it.
/// Returns that function's body elements and its binders.
fn lower_wrapped(
    prefix: &str,
    fragment: &str,
    suffix: &str,
) -> Result<(Vec<RecExpr<CSubset>>, Vec<(String, String)>), PatternError> {
    let source = format!("{prefix}{fragment}{suffix}");
    if let Err(error) = parse(&source, Mode::Strict) {
        let reason = error.diagnostics.first().map_or_else(String::new, |d| {
            let at = within(Span::new(d.span.start, d.span.end), prefix, fragment);
            format!("{} at {at}", d.message)
        });
        return Err(PatternError::Syntax(reason));
    }
    let unit = normalize(build_translation_unit(&source));
    let function = match unit.items.as_slice() {
        [item] => match &item.kind {
            ItemKind::Function(function) => function,
            _ => return Err(PatternError::NotOneFunction),
        },
        _ => return Err(PatternError::NotOneFunction),
    };
    let ((lowered, _spans), binders) = lower_function_named(function).map_err(|error| {
        let at = within(error.span, prefix, fragment);
        PatternError::Unlowerable(format!("unsupported {} at {at}", error.kind))
    })?;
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
    let (elements, binders) = lower_wrapped("int __pat() { return ", fragment, "; }")?;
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
    let (elements, binders) = lower_wrapped("void __pat() { ", fragment, " }")?;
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
