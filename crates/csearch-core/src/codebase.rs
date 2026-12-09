//! A loaded translation unit that patterns are searched against.

use slotted_egraphs::{ematch_all, AppliedId, EGraph, Pattern, Subst};

use crate::abt::{LoweredUnit, Skipped};
use crate::analysis::CAnalysis;
use crate::lang::CSubset;

/// Why a search could not run.
#[derive(Debug)]
pub enum SearchError {
    /// The pattern text did not parse; holds the parser's message.
    Pattern(String),
}

/// Parses `text`, rejecting empty or unbalanced input the fork's parser would panic on.
fn parse_pattern(text: &str) -> Result<Pattern<CSubset>, SearchError> {
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1).ok_or_else(|| unbalanced(text))?,
            _ => {}
        }
    }
    if depth != 0 || text.trim().is_empty() {
        return Err(unbalanced(text));
    }
    Pattern::parse(text).map_err(|error| SearchError::Pattern(format!("{error:?}")))
}

fn unbalanced(text: &str) -> SearchError {
    SearchError::Pattern(format!("empty or unbalanced pattern: {text:?}"))
}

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

    /// Finds every e-class holding a node that matches the S-expression `pattern`.
    pub fn search_expr(&self, pattern: &str) -> Result<Vec<Subst>, SearchError> {
        Ok(ematch_all(&self.egraph, &parse_pattern(pattern)?))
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

    const ADD: &str = "int f(int a, int b) { int c; c = a + b; return c; }";

    #[test]
    fn a_binary_operation_is_found() {
        assert_eq!(code_base(ADD).search_expr("(add ?a ?b)").unwrap().len(), 1);
    }

    #[test]
    fn a_binary_operation_is_found_nested_in_an_assignment() {
        let cb = code_base("int f(int a) { int c; c = a * 2 + 1; return c; }");
        assert_eq!(cb.search_expr("(mul ?a ?b)").unwrap().len(), 1);
    }

    #[test]
    fn a_pattern_with_no_match_is_empty() {
        assert!(code_base(ADD).search_expr("(sub ?a ?b)").unwrap().is_empty());
    }

    #[test]
    fn a_malformed_pattern_is_an_error() {
        let cb = code_base(ADD);
        for text in ["(add ?a", "", "   ", "(", "(add ?a))", ")("] {
            let result = cb.search_expr(text);
            assert!(matches!(result, Err(SearchError::Pattern(_))), "{text:?}");
        }
    }

    #[test]
    fn a_repeated_variable_needs_the_same_class() {
        let same = code_base("int f(int a, int b) { return a + a; }");
        assert_eq!(same.search_expr("(add ?x ?x)").unwrap().len(), 1);
        let different = code_base("int f(int a, int b) { return a + b; }");
        assert_eq!(different.search_expr("(add ?x ?x)").unwrap().len(), 0);
    }

    #[test]
    fn an_empty_unit_has_no_matches() {
        assert!(code_base("").search_expr("(add ?a ?b)").unwrap().is_empty());
    }
}
