//! Stage-3 lowering of a whole translation unit: one `Unit` node over the
//! functions that lower, and a report of what did not.

use slotted_egraphs::{PartialOrder, RecExpr};

use super::{assemble, lower_function, placeholder, Lowered, UnsupportedError};
use crate::cast::{Identifier, ItemKind, TranslationUnit};
use crate::lang::CSubset;
use crate::span::SpanTree;

/// A top-level item left out of the unit, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The function's name; `None` for an item that is not a nameable function.
    pub name: Option<Identifier>,
    pub error: UnsupportedError,
}

/// The `Unit` node and its spans, plus what was left out.
#[derive(Debug, Clone)]
pub struct LoweredUnit {
    pub expr: RecExpr<CSubset>,
    pub spans: SpanTree,
    pub skipped: Vec<Skipped>,
    /// Functions that lowered.
    pub lowered: usize,
    /// Function definitions seen, whether or not they lowered.
    pub seen: usize,
}

impl LoweredUnit {
    /// Takes every span, the tree's and each skipped item's, back to the original source through `map`.
    pub fn remap_spans(&mut self, map: &crate::source_rewrite::SpanMap) {
        self.spans.remap(map);
        for skipped in &mut self.skipped {
            skipped.error.span = map.to_original(skipped.error.span);
        }
    }
}

/// Lowers every function of `unit` into one `Unit` node, skipping and reporting the rest.
pub fn lower_translation_unit(unit: &TranslationUnit) -> LoweredUnit {
    let mut functions: Vec<Lowered> = Vec::new();
    let mut skipped: Vec<Skipped> = Vec::new();
    let mut seen = 0;

    for item in &unit.items {
        match &item.kind {
            ItemKind::Function(function) => {
                match lower_function(function) {
                    Ok(result) => functions.push(result),
                    Err(error) => skipped.push(Skipped {
                        name: Some(function.name.clone()),
                        error,
                    }),
                }
                seen += 1;
            }
            ItemKind::Unsupported { kind } => {
                // Stage 1 reports a function definition it cannot name under this label.
                if kind == "FuncDef" {
                    seen += 1;
                }
                skipped.push(Skipped {
                    name: None,
                    error: UnsupportedError {
                        kind: kind.clone(),
                        span: item.span,
                    },
                });
            }
        }
    }

    let lowered = functions.len();
    let order = PartialOrder::new(vec![placeholder(); lowered], Vec::new());
    let (expr, spans) = assemble(CSubset::Unit(order), unit.span, functions);
    LoweredUnit {
        expr,
        spans,
        skipped,
        lowered,
        seen,
    }
}
