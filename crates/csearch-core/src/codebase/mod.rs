//! A loaded translation unit that patterns are searched against.

pub(crate) mod pattern;
mod rules;
mod saturate;
mod search;

#[cfg(test)]
mod tests;

use slotted_egraphs::{AppliedId, EGraph, Language, PoMatch, RecExpr, Rewrite};

use crate::analysis::CAnalysis;
use crate::lang::CSubset;
use crate::span::{Span, SpanTree};
use crate::subset::{LoweredUnit, Skipped};

pub use crate::rewrite::{RuleError, RuleSpec, When};
pub use pattern::SearchError;
pub use saturate::{SaturateError, SaturationLimits};
pub use slotted_egraphs::{Report, StopReason};
pub use search::{Match, StatementMatch};

/// Inserts `expr` into `egraph` and records each node's span from `tree` in its e-class.
fn add_with_spans(
    egraph: &mut EGraph<CSubset, CAnalysis>,
    expr: RecExpr<CSubset>,
    tree: &SpanTree,
) -> AppliedId {
    debug_assert_eq!(expr.children.len(), tree.children.len());
    let mut node = expr.node;
    let mut refs = node.applied_id_occurrences_mut();
    for (i, child) in expr.children.into_iter().enumerate() {
        *refs[i] = add_with_spans(egraph, child, &tree.children[i]);
    }
    let id = egraph.add(node);
    egraph.analysis_data_mut(id.id).1.insert(tree.span);
    id
}

/// A lowered unit held in an e-graph, with the report of what did not lower.
pub struct CodeBase {
    egraph: EGraph<CSubset, CAnalysis>,
    pub skipped: Vec<Skipped>,
    pub lowered: usize,
    pub seen: usize,
    rules: Vec<Rewrite<CSubset, CAnalysis>>,
    rule_names: Vec<String>,
    usable: bool,
}

impl CodeBase {
    /// Adds the unit's expression to a fresh e-graph, recording each node's span.
    pub fn load(unit: LoweredUnit) -> CodeBase {
        CodeBase::load_with(unit, CAnalysis::default())
    }

    /// Returns a text listing of every e-class in the e-graph, for debugging.
    pub fn dump_egraph(&self) -> String {
        self.egraph.dump()
    }

    /// Like `load`, with the given analysis settings.
    pub fn load_with(unit: LoweredUnit, analysis: CAnalysis) -> CodeBase {
        let mut egraph = EGraph::new(analysis);
        add_with_spans(&mut egraph, unit.expr, &unit.spans);
        CodeBase {
            egraph,
            skipped: unit.skipped,
            lowered: unit.lowered,
            seen: unit.seen,
            rules: Vec::new(),
            rule_names: Vec::new(),
            usable: true,
        }
    }

    /// Lists the source spans recorded for the e-class of `id`, sorted and without duplicates.
    fn spans_of(&self, id: &AppliedId) -> Vec<Span> {
        let mut spans: Vec<Span> = self.egraph.analysis_data(id.id).1.iter().copied().collect();
        spans.sort();
        spans
    }

    /// Lists, for each non-`...` token of `matched`, the spans of the statement that token took.
    fn statement_spans(&self, matched: &PoMatch<CSubset>) -> Vec<Vec<Span>> {
        matched
            .assignment
            .iter()
            .map(|&index| self.spans_of(&matched.node.elements[index]))
            .collect()
    }
}
