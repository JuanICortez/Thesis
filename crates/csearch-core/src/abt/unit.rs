//! Stage-3 lowering of a whole translation unit: one `Unit` node over the
//! functions that lower, and a report of what did not.

use slotted_egraphs::{PartialOrder, RecExpr};

use super::lower::{assemble, lower_function, placeholder, Lowered, UnsupportedError};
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::CAnalysis;
    use crate::lower::build_translation_unit;
    use crate::normalize::normalize;
    use slotted_egraphs::{EGraph, Symbol};

    fn normalized(src: &str) -> TranslationUnit {
        normalize(build_translation_unit(src))
    }

    fn unit_of(src: &str) -> LoweredUnit {
        lower_translation_unit(&normalized(src))
    }

    fn function_names(lowered: &LoweredUnit) -> Vec<Symbol> {
        lowered
            .expr
            .children
            .iter()
            .map(|child| match &child.node {
                CSubset::Fn(name, _) => *name,
                other => panic!("expected Fn, got {other:?}"),
            })
            .collect()
    }

    fn assert_same_shape(re: &RecExpr<CSubset>, tree: &SpanTree) {
        assert_eq!(re.children.len(), tree.children.len());
        for (child, subtree) in re.children.iter().zip(&tree.children) {
            assert_same_shape(child, subtree);
        }
    }

    fn assert_unit_without_order(lowered: &LoweredUnit, elements: usize) {
        match &lowered.expr.node {
            CSubset::Unit(po) => {
                assert_eq!(po.elements.len(), elements);
                assert!(po.order.is_empty());
            }
            other => panic!("expected Unit, got {other:?}"),
        }
    }

    #[test]
    fn every_function_that_lowers_is_an_element_in_source_order() {
        let lowered = unit_of("int f(int x) { return x; } int g(int y) { return y + 1; }");
        assert_unit_without_order(&lowered, 2);
        assert_eq!(
            function_names(&lowered),
            vec![Symbol::from("f"), Symbol::from("g")]
        );
        assert!(lowered.skipped.is_empty());
        assert_eq!((lowered.lowered, lowered.seen), (2, 2));
    }

    #[test]
    fn a_function_that_fails_is_skipped_and_reported() {
        let unit = normalized("int f(int x) { return x; } int g(int y) { goto end; return y; }");
        let goto_span = unit.functions().nth(1).unwrap().body.statements[0].span;
        let lowered = lower_translation_unit(&unit);

        assert_unit_without_order(&lowered, 1);
        assert_eq!(function_names(&lowered), vec![Symbol::from("f")]);
        assert_eq!(lowered.skipped.len(), 1);
        assert_eq!(lowered.skipped[0].name, Some(Identifier("g".to_string())));
        assert_eq!(lowered.skipped[0].error.span, goto_span);
        assert_eq!((lowered.lowered, lowered.seen), (1, 2));
    }

    #[test]
    fn an_unsupported_item_is_listed_but_not_counted_as_a_function() {
        let lowered = unit_of("int x = 3; int f(void) { return 0; }");
        assert_unit_without_order(&lowered, 1);
        assert_eq!(lowered.skipped.len(), 1);
        assert_eq!(lowered.skipped[0].name, None);
        assert_eq!((lowered.lowered, lowered.seen), (1, 1));
    }

    #[test]
    fn a_unit_where_nothing_lowers_is_an_empty_unit() {
        let lowered = unit_of("int f(int x) { goto end; return x; }");
        assert_unit_without_order(&lowered, 0);
        assert_eq!((lowered.lowered, lowered.seen), (0, 1));
        assert_eq!(lowered.skipped.len(), 1);
    }

    #[test]
    fn an_empty_source_is_an_empty_unit() {
        let lowered = unit_of("");
        assert_unit_without_order(&lowered, 0);
        assert!(lowered.skipped.is_empty());
        assert_eq!((lowered.lowered, lowered.seen), (0, 0));
    }

    #[test]
    fn two_identical_functions_are_two_elements() {
        let lowered = unit_of("int f(void) { return 0; } int f(void) { return 0; }");
        assert_unit_without_order(&lowered, 2);
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis);
        let root = eg.add_expr(lowered.expr);
        let kept = eg
            .enodes_applied(&root)
            .into_iter()
            .find_map(|node| match node {
                CSubset::Unit(po) => Some(po.elements.len()),
                _ => None,
            });
        assert_eq!(kept, Some(2));
    }

    #[test]
    fn functions_with_equal_bodies_share_a_body_class() {
        let lowered = unit_of("int f(int a) { return a + 1; } int g(int b) { return b + 1; }");
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis);
        let fns: Vec<_> = lowered
            .expr
            .children
            .iter()
            .map(|f| eg.add_expr(f.clone()))
            .collect();
        let bodies: Vec<_> = lowered
            .expr
            .children
            .iter()
            .map(|f| eg.add_expr(f.children[0].clone()))
            .collect();
        assert!(eg.eq(&bodies[0], &bodies[1]));
        assert!(!eg.eq(&fns[0], &fns[1]));
    }

    #[test]
    fn an_unnameable_function_definition_counts_as_a_function_seen() {
        let lowered = unit_of("void f(int) { } int g(void) { return 0; }");
        assert_eq!((lowered.lowered, lowered.seen), (1, 2));
        assert_eq!(lowered.skipped.len(), 1);
        assert_eq!(lowered.skipped[0].name, None);
        assert_eq!(lowered.skipped[0].error.kind, "FuncDef");
    }

    #[test]
    fn the_span_tree_mirrors_the_unit() {
        let unit = normalized("int f(int x) { return x; } int g(void) { return 0; }");
        let lowered = lower_translation_unit(&unit);
        assert_same_shape(&lowered.expr, &lowered.spans);
        assert_eq!(lowered.spans.span, unit.span);
        for (tree, function) in lowered.spans.children.iter().zip(unit.functions()) {
            assert_eq!(tree.span, function.span);
        }
    }
}
