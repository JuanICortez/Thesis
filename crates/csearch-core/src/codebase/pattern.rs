use crate::lang::CSubset;
use slotted_egraphs::{PartialOrder, Pattern, PoToken};

/// Why a search could not run.
#[derive(Debug)]
pub enum SearchError {
    /// The pattern text did not parse; holds the parser's message.
    Pattern(String),
    /// A saturation was abandoned, so there is no e-graph left to search.
    Unusable,
}

/// Parses `text`, rejecting empty, unbalanced or substitution input the fork would panic on.
pub(crate) fn parse_pattern(text: &str) -> Result<Pattern<CSubset>, SearchError> {
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '[' | ']' => return Err(substitution(text)),
            ':' if chars.peek() == Some(&'=') => return Err(substitution(text)),
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1).ok_or_else(|| unbalanced(text))?,
            _ => {}
        }
    }
    if depth != 0 || text.trim().is_empty() {
        return Err(unbalanced(text));
    }
    Pattern::parse_po(text, body_order).map_err(|error| SearchError::Pattern(format!("{error:?}")))
}

/// Turns statement tokens into a partial-order pattern; `"..."` is the ellipsis.
pub(super) fn statement_tokens(
    tokens: &[&str],
) -> Result<Vec<PoToken<Pattern<CSubset>>>, SearchError> {
    tokens
        .iter()
        .map(|&token| match token.trim() {
            "..." => Ok(PoToken::Ellipsis),
            pattern => parse_pattern(pattern).map(PoToken::Elem),
        })
        .collect()
}

/// The order of a `Body` node, the only node whose statements a statement pattern ranges over.
pub(crate) fn body_order(node: &CSubset) -> Option<&PartialOrder> {
    match node {
        CSubset::Body(body) => Some(&body.elem),
        _ => None,
    }
}

fn substitution(text: &str) -> SearchError {
    SearchError::Pattern(format!("substitution patterns cannot be searched: {text:?}"))
}

fn unbalanced(text: &str) -> SearchError {
    SearchError::Pattern(format!("empty or unbalanced pattern: {text:?}"))
}
