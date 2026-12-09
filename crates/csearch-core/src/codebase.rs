//! A loaded translation unit that patterns are searched against.

use slotted_egraphs::{AppliedId, EGraph};

use crate::abt::{LoweredUnit, Skipped};
use crate::analysis::CAnalysis;
use crate::lang::CSubset;

/// A lowered unit held in an e-graph, with the report of what did not lower.
pub struct CodeBase {
    egraph: EGraph<CSubset, CAnalysis>,
    root: AppliedId,
    pub skipped: Vec<Skipped>,
    pub lowered: usize,
    pub seen: usize,
}

impl CodeBase {
    /// Adds the unit's expression to a fresh e-graph, dropping its spans.
    pub fn load(unit: LoweredUnit) -> CodeBase {
        let mut egraph = EGraph::new(CAnalysis);
        let root = egraph.add_expr(unit.expr);
        CodeBase {
            egraph,
            root,
            skipped: unit.skipped,
            lowered: unit.lowered,
            seen: unit.seen,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abt::lower_translation_unit;
    use crate::lang::CSubset;
    use crate::lower::build_translation_unit;
    use crate::normalize::normalize;

    pub(super) fn code_base(src: &str) -> CodeBase {
        CodeBase::load(lower_translation_unit(&normalize(build_translation_unit(
            src,
        ))))
    }

    #[test]
    fn load_keeps_the_unit_reporting() {
        let cb = code_base("int f(int x) { goto end; return x; } int g(int y) { return y; }");
        assert_eq!((cb.lowered, cb.seen), (1, 2));
        assert_eq!(cb.skipped.len(), 1);
    }

    #[test]
    fn load_adds_the_unit_to_the_egraph() {
        let cb = code_base("int f(void) { return 0; }");
        let nodes = cb.egraph.enodes_applied(&cb.egraph.find_applied_id(&cb.root));
        let units: Vec<_> = nodes
            .iter()
            .filter_map(|n| match n {
                CSubset::Unit(po) => Some(po.elements.len()),
                _ => None,
            })
            .collect();
        assert_eq!(units, vec![1]);
    }

    #[test]
    fn an_empty_source_loads() {
        assert_eq!(code_base("").lowered, 0);
    }
}
