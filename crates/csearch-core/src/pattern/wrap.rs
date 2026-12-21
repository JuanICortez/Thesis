//! Wraps a C fragment into one function and runs it through translate, normalize and lower.

use slotted_egraphs::RecExpr;
use treecparser::{parse, Mode};

use super::PatternError;
use crate::cast::{Function, Item, ItemKind, TranslationUnit};
use crate::lang::CSubset;
use crate::fold::fold_constants;
use crate::normalize::normalize;
use crate::span::Span;
use crate::subset::lower_function_named;
use crate::translate::build_translation_unit;

/// A fragment placed between a prefix and a suffix so the three together form one C function.
struct Wrapped<'a> {
    prefix: &'a str,
    fragment: &'a str,
    suffix: &'a str,
}

impl Wrapped<'_> {
    /// The complete C source: prefix, fragment and suffix.
    fn source(&self) -> String {
        format!("{}{}{}", self.prefix, self.fragment, self.suffix)
    }

    /// Rewrites a span of the complete source as `start..end` offsets inside the fragment.
    fn within(&self, span: Span) -> String {
        let shift = |offset: usize| offset.saturating_sub(self.prefix.len()).min(self.fragment.len());
        format!("{}..{}", shift(span.start), shift(span.end))
    }
}

/// Fails with `Syntax` when `source` is not valid C, locating the error inside the fragment.
fn check_syntax(wrapped: &Wrapped, source: &str) -> Result<(), PatternError> {
    let Err(error) = parse(source, Mode::Strict) else {
        return Ok(());
    };
    let reason = error.diagnostics.first().map_or_else(String::new, |d| {
        format!("{} at {}", d.message, wrapped.within(Span::new(d.span.start, d.span.end)))
    });
    Err(PatternError::Syntax(reason))
}

/// Returns the only function of `unit`, or fails with `NotOneFunction`.
fn single_function(unit: &TranslationUnit) -> Result<&Function, PatternError> {
    match unit.items.as_slice() {
        [Item { kind: ItemKind::Function(function), .. }] => Ok(function),
        _ => Err(PatternError::NotOneFunction),
    }
}

/// Lowers `function` keeping its identifier names; returns the lowered tree and its binders.
fn lower_with_binders(
    wrapped: &Wrapped,
    function: &Function,
) -> Result<(RecExpr<CSubset>, Vec<(String, String)>), PatternError> {
    let ((lowered, _spans), binders) = lower_function_named(function).map_err(|error| {
        PatternError::Unlowerable(format!("unsupported {} at {}", error.kind, wrapped.within(error.span)))
    })?;
    let binders = binders
        .into_iter()
        .map(|(slot, name)| (slot.to_string(), name.0))
        .collect();
    Ok((lowered, binders))
}

/// Returns the elements of the `Body` that the lowered function holds as its first child.
fn body_elements(lowered: RecExpr<CSubset>) -> Result<Vec<RecExpr<CSubset>>, PatternError> {
    lowered
        .children
        .into_iter()
        .next()
        .filter(|body| matches!(body.node, CSubset::Body(_)))
        .map(|body| body.children)
        .ok_or_else(|| PatternError::WrongShape("the function has no body".to_string()))
}

/// Wraps `fragment` between `prefix` and `suffix` into one function, then translates, normalizes and lowers it.
/// Returns that function's body elements and its binders.
pub(super) fn lower_wrapped(
    prefix: &str,
    fragment: &str,
    suffix: &str,
) -> Result<(Vec<RecExpr<CSubset>>, Vec<(String, String)>), PatternError> {
    let wrapped = Wrapped { prefix, fragment, suffix };
    let source = wrapped.source();
    check_syntax(&wrapped, &source)?;
    let unit = fold_constants(normalize(build_translation_unit(&source)));
    let function = single_function(&unit)?;
    let (lowered, binders) = lower_with_binders(&wrapped, function)?;
    Ok((body_elements(lowered)?, binders))
}
