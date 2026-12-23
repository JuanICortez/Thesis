//! Prints a lowered statement as pattern syntax, which `RecExpr`'s `Display` is not for nested bodies.

use slotted_egraphs::{Language, RecExpr, SyntaxElem};

use crate::lang::CSubset;

/// Prints `expr` as a pattern, writing every nested body as `(body ...)` without its order edges.
pub(super) fn render(expr: &RecExpr<CSubset>) -> String {
    if !holds_body(expr) {
        return expr.to_string();
    }
    let op = match &expr.node {
        CSubset::Body(_) => "body".to_string(),
        node => node
            .to_syntax()
            .into_iter()
            .find_map(|element| match element {
                SyntaxElem::String(name) => Some(name),
                _ => None,
            })
            .unwrap_or_default(),
    };
    let children: String = expr.children.iter().map(|child| format!(" {}", render(child))).collect();
    format!("({op}{children})")
}

/// Whether `expr` is a body or has one anywhere below it.
fn holds_body(expr: &RecExpr<CSubset>) -> bool {
    matches!(expr.node, CSubset::Body(_)) || expr.children.iter().any(holds_body)
}
