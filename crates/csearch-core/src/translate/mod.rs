//! Stage 1: C source → CAst.
//!
//! Translation only — no semantic rewriting happens here. Rewriting is
//! [`crate::source_rewrite`]'s job, and keeping the two apart is the point of
//! the split: this module changes when the C *grammar* coverage changes, that
//! one when a *rewrite* changes.
//!
//! Contract: total, never panics, never silently drops. Anything not modelled
//! becomes an `Unsupported` node rather than nothing. An `Unsupported` label
//! is the treecparser node name (`For`, `Goto`, ...), or the tree-sitter kind
//! it carries for a construct it could not lift.

mod expressions;
mod items;
mod ops;
mod statements;
mod storage;
#[cfg(test)]
mod tests;

use treecparser::ast::{Kind, Node};
use treecparser::{parse, Mode};

use crate::cast::{Item, ItemKind, TranslationUnit};
use crate::span::Span;

struct ASTBuilder;

pub fn build_translation_unit(source: &str) -> TranslationUnit {
    ASTBuilder.build_translation_unit(source)
}

pub(super) fn span_of(node: &Node) -> Span {
    Span::new(node.span.start, node.span.end)
}

/// The label an `Unsupported` node reports for `node`.
pub(super) fn label(node: &Node) -> String {
    match &node.kind {
        Kind::Unsupported { ts_kind } => ts_kind.clone(),
        kind => kind.name().to_string(),
    }
}

impl ASTBuilder {
    /// Every top-level item treecparser produced, in source order: the lifted
    /// nodes plus the ones it reports as skipped (preprocessor lines, ...).
    pub fn build_translation_unit(&self, source: &str) -> TranslationUnit {
        // `Recover` never fails and always returns a `FileAST`; the fallback
        // keeps the contract total anyway.
        let parsed = match parse(source, Mode::Recover) {
            Ok(parsed) if matches!(parsed.ast.kind, Kind::FileAst { .. }) => parsed,
            _ => return self.unparsed_unit(source),
        };
        let Kind::FileAst { ext } = &parsed.ast.kind else {
            return self.unparsed_unit(source);
        };

        let mut items: Vec<Item> = ext
            .iter()
            .map(|node| Item::new(self.build_item(node), span_of(node)))
            .chain(parsed.skipped.iter().map(|skipped| {
                Item::new(
                    ItemKind::Unsupported {
                        kind: skipped.ts_kind.to_string(),
                    },
                    Span::new(skipped.span.start, skipped.span.end),
                )
            }))
            .collect();
        items.sort_by_key(|item| item.span.start);

        TranslationUnit {
            items,
            span: span_of(&parsed.ast),
        }
    }

    /// The whole source as a single unsupported item.
    fn unparsed_unit(&self, source: &str) -> TranslationUnit {
        let span = Span::new(0, source.len());
        TranslationUnit {
            items: vec![Item::new(
                ItemKind::Unsupported {
                    kind: "FileAST".to_string(),
                },
                span,
            )],
            span,
        }
    }
}
