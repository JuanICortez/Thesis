//! A loaded translation unit that patterns are searched against.

use slotted_egraphs::{
    ematch_all_with_roots, AppliedId, EGraph, Language, PartialOrder, Pattern, PoMatch, PoSearcher,
    PoToken, RecExpr, Searcher, Subst,
};

use crate::abt::{LoweredUnit, Skipped};
use crate::analysis::CAnalysis;
use crate::lang::CSubset;
use crate::span::{Span, SpanTree};

/// Why a search could not run.
#[derive(Debug)]
pub enum SearchError {
    /// The pattern text did not parse; holds the parser's message.
    Pattern(String),
}

/// Parses `text`, rejecting empty, unbalanced or substitution input the fork would panic on.
fn parse_pattern(text: &str) -> Result<Pattern<CSubset>, SearchError> {
    if text.contains(['[', ']']) || text.contains(":=") {
        return Err(SearchError::Pattern(format!(
            "substitution patterns cannot be searched: {text:?}"
        )));
    }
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

/// Turns statement tokens into a partial-order pattern; `"..."` is the ellipsis.
fn statement_tokens(tokens: &[&str]) -> Result<Vec<PoToken<Pattern<CSubset>>>, SearchError> {
    tokens
        .iter()
        .map(|&token| match token.trim() {
            "..." => Ok(PoToken::Ellipsis),
            pattern => parse_pattern(pattern).map(PoToken::Elem),
        })
        .collect()
}

/// The order of a `Body` node, the only node whose statements a statement pattern ranges over.
fn body_order(node: &CSubset) -> Option<&PartialOrder> {
    match node {
        CSubset::Body(body) => Some(&body.elem),
        _ => None,
    }
}

fn unbalanced(text: &str) -> SearchError {
    SearchError::Pattern(format!("empty or unbalanced pattern: {text:?}"))
}

/// An expression match: the variable bindings and every source span where the matched shape occurs.
#[derive(Debug, Clone)]
pub struct Match {
    pub subst: Subst,
    pub spans: Vec<Span>,
}

/// A statement-sequence match: the fork's match and, per pattern element, where its statement is.
#[derive(Clone)]
pub struct StatementMatch {
    pub matched: PoMatch,
    pub spans: Vec<Vec<Span>>,
}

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
    root: AppliedId,
    pub skipped: Vec<Skipped>,
    pub lowered: usize,
    pub seen: usize,
}

impl CodeBase {
    /// Adds the unit's expression to a fresh e-graph, recording each node's span.
    pub fn load(unit: LoweredUnit) -> CodeBase {
        let mut egraph = EGraph::new(CAnalysis);
        let root = add_with_spans(&mut egraph, unit.expr, &unit.spans);
        CodeBase {
            egraph,
            root,
            skipped: unit.skipped,
            lowered: unit.lowered,
            seen: unit.seen,
        }
    }

    /// Lists the source spans recorded for the e-class of `id`, sorted and without duplicates.
    fn spans_of(&self, id: &AppliedId) -> Vec<Span> {
        let mut spans: Vec<Span> = self.egraph.analysis_data(id.id).1.iter().copied().collect();
        spans.sort();
        spans
    }

    /// Finds every e-class holding a node that matches the S-expression `pattern`.
    pub fn search_expr(&self, pattern: &str) -> Result<Vec<Match>, SearchError> {
        let pattern = parse_pattern(pattern)?;
        Ok(ematch_all_with_roots(&self.egraph, &pattern)
            .into_iter()
            .map(|(root, subst)| Match {
                subst,
                spans: self.spans_of(&root),
            })
            .collect())
    }

    /// Lists, for each non-`...` token of `matched`, the spans of the statement that token took.
    fn statement_spans(&self, matched: &PoMatch) -> Vec<Vec<Span>> {
        matched
            .assignment
            .iter()
            .map(|&index| self.spans_of(&matched.node.elements[index]))
            .collect()
    }

    /// Finds every `Body` whose whole statement order matches `tokens`.
    pub fn search_statements(&self, tokens: &[&str]) -> Result<Vec<StatementMatch>, SearchError> {
        let searcher = PoSearcher {
            pattern: statement_tokens(tokens)?,
            get_po: body_order,
        };
        Ok(searcher
            .search(&self.egraph)
            .into_iter()
            .map(|matched| StatementMatch {
                spans: self.statement_spans(&matched),
                matched,
            })
            .collect())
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
        let nodes = cb
            .egraph
            .enodes_applied(&cb.egraph.find_applied_id(&cb.root));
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

    #[test]
    fn load_records_a_functions_span() {
        let src = "int f(void) { return 0; }";
        let cb = code_base(src);
        let unit = cb
            .egraph
            .enodes_applied(&cb.egraph.find_applied_id(&cb.root));
        let function = unit
            .iter()
            .find_map(|n| match n {
                CSubset::Unit(po) => po.elements.first().cloned(),
                _ => None,
            })
            .unwrap();
        let spans = cb.spans_of(&function);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].slice(src), src);
    }

    #[test]
    fn a_repeated_constant_collects_every_occurrence() {
        let src = "void f(int c, int d) { c = 1; d = 1; }";
        let cb = code_base(src);
        let one = cb.egraph.lookup(&CSubset::Num(1)).unwrap();
        let spans = cb.spans_of(&one);
        assert_eq!(spans.len(), 2);
        assert!(spans.iter().all(|s| s.slice(src) == "1"));
        assert!(spans[0] < spans[1]);
    }

    #[test]
    fn an_empty_source_still_loads_with_spans() {
        let cb = code_base("");
        assert_eq!(cb.lowered, 0);
    }

    const ADD: &str = "int f(int a, int b) { int c; c = a + b; return c; }";

    #[test]
    fn a_binary_operation_is_found() {
        assert_eq!(code_base(ADD).search_expr("(add ?a ?b)").unwrap().len(), 1);
    }

    #[test]
    fn a_match_reports_where_it_is() {
        let cb = code_base(ADD);
        let matches = cb.search_expr("(add ?a ?b)").unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].spans.len(), 1);
        assert_eq!(matches[0].spans[0].slice(ADD), "a + b");
    }

    #[test]
    fn same_shape_statements_are_one_match_with_two_spans() {
        let src = "void f(int a, int b, int c, int d) { c = a; d = b; }";
        let matches = code_base(src).search_expr("(assign ?l ?r)").unwrap();
        assert_eq!(matches.len(), 1);
        let spans = &matches[0].spans;
        assert_eq!(spans.len(), 2);
        assert!(spans[0] < spans[1]);
        assert_eq!(spans[0].slice(src), "c = a");
        assert_eq!(spans[1].slice(src), "d = b");
    }

    #[test]
    fn a_nested_match_reports_its_own_span() {
        let src = "int f(int a) { int c; c = a * 2 + 1; return c; }";
        let matches = code_base(src).search_expr("(mul ?a ?b)").unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].spans.len(), 1);
        assert_eq!(matches[0].spans[0].slice(src), "a * 2");
    }

    #[test]
    fn a_binary_operation_is_found_nested_in_an_assignment() {
        let cb = code_base("int f(int a) { int c; c = a * 2 + 1; return c; }");
        assert_eq!(cb.search_expr("(mul ?a ?b)").unwrap().len(), 1);
    }

    #[test]
    fn a_pattern_with_no_match_is_empty() {
        assert!(code_base(ADD)
            .search_expr("(sub ?a ?b)")
            .unwrap()
            .is_empty());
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
    fn substitution_patterns_are_an_error_not_a_panic() {
        let cb = code_base(ADD);
        let texts = [
            "?x[",
            "?x[?y",
            "?x[?y := ?z",
            "?x[?y := ?z]",
            "(add ?a ?b)[?a := ?b]",
        ];
        for text in texts {
            assert!(
                matches!(cb.search_expr(text), Err(SearchError::Pattern(_))),
                "{text:?}"
            );
        }
        let result = cb.search_statements(&["?x[?y := ?z]"]);
        assert!(matches!(result, Err(SearchError::Pattern(_))));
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

    const ONE: &str = "void f(int a, int c) { c = a; }";
    const TWO: &str = "void f(int a, int c, int d) { c = a; d = c; }";
    const ASSIGN: &str = "(assign ?l ?r)";

    fn statements(src: &str, tokens: &[&str]) -> usize {
        code_base(src).search_statements(tokens).unwrap().len()
    }

    #[test]
    fn a_lone_assignment_matches_without_an_ellipsis() {
        assert_eq!(statements(ONE, &[ASSIGN]), 1);
    }

    #[test]
    fn a_bare_pattern_must_cover_the_whole_body() {
        assert_eq!(statements(TWO, &[ASSIGN]), 0);
    }

    #[test]
    fn a_trailing_ellipsis_only_reaches_the_start_of_a_chain() {
        assert_eq!(statements(TWO, &[ASSIGN, "..."]), 1);
    }

    #[test]
    fn an_ellipsis_on_both_sides_finds_any_assignment() {
        assert_eq!(statements(TWO, &["...", ASSIGN, "..."]), 2);
    }

    #[test]
    fn an_assignment_in_two_different_bodies_matches_twice() {
        let src = "void f(int a, int c) { c = a; } void g(int a, int c) { c = a + 1; }";
        assert_eq!(statements(src, &[ASSIGN]), 2);
    }

    #[test]
    fn identical_bodies_are_one_match_because_the_egraph_shares_them() {
        let src = "void f(int a, int c) { c = a; } void g(int a, int c) { c = a; }";
        assert_eq!(statements(src, &[ASSIGN]), 1);
    }

    fn texts<'a>(src: &'a str, spans: &[Span]) -> Vec<&'a str> {
        spans.iter().map(|s| s.slice(src)).collect()
    }

    #[test]
    fn same_shape_statements_each_report_every_location() {
        let matches = code_base(TWO)
            .search_statements(&["...", ASSIGN, "..."])
            .unwrap();
        assert_eq!(matches.len(), 2);
        for m in &matches {
            assert_eq!(m.spans.len(), 1);
            assert_eq!(texts(TWO, &m.spans[0]), vec!["c = a", "d = c"]);
        }
    }

    #[test]
    fn a_sequence_reports_one_span_list_per_element() {
        let src = "void f(int a, int c, int d) { c = a; d = c + 1; }";
        let matches = code_base(src)
            .search_statements(&["(assign ?x ?y)", "(assign ?z (add ?x ?w))"])
            .unwrap();
        assert_eq!(matches.len(), 1);
        let spans = &matches[0].spans;
        assert_eq!(spans.len(), 2);
        assert_eq!(texts(src, &spans[0]), vec!["c = a"]);
        assert_eq!(texts(src, &spans[1]), vec!["d = c + 1"]);
    }

    #[test]
    fn an_ellipsis_alone_has_no_statement_spans() {
        let matches = code_base(TWO).search_statements(&["..."]).unwrap();
        assert!(!matches.is_empty());
        assert!(matches.iter().all(|m| m.spans.is_empty()));
    }

    #[test]
    fn the_same_assignment_in_two_functions_reports_both() {
        let src = "void f(int a, int c) { c = a; } void g(int a, int c) { c = a; }";
        let matches = code_base(src).search_statements(&[ASSIGN]).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].spans[0].len(), 2);
    }

    #[test]
    fn a_unit_with_nothing_lowered_reports_no_spans() {
        let cb = code_base("int f(void) { goto end; return 0; }");
        assert!(cb
            .search_statements(&["...", ASSIGN, "..."])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn statements_respect_order() {
        assert_eq!(statements(TWO, &["(assign ?x ?y)", "(assign ?z ?w)"]), 1);
    }

    #[test]
    fn an_ellipsis_alone_matches_a_body() {
        assert!(statements(TWO, &["..."]) >= 1);
    }

    #[test]
    fn a_malformed_statement_pattern_is_an_error() {
        let result = code_base(ONE).search_statements(&["(assign ?l"]);
        assert!(matches!(result, Err(SearchError::Pattern(_))));
    }

    #[test]
    fn an_assignment_of_a_binary_op() {
        let src = "void f(int a, int b, int c) { c = a + b; }";
        assert_eq!(statements(src, &["(assign ?l (add ?a ?b))"]), 1);
    }

    #[test]
    fn a_unit_with_nothing_lowered_has_no_statement_matches() {
        let src = "int f(void) { goto end; return 0; }";
        assert_eq!(statements(src, &["...", ASSIGN, "..."]), 0);
    }
}
