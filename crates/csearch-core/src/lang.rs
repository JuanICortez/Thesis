// CSubset language definition (define_language!)
use slotted_egraphs::{
    define_language, AppliedId, Language, LanguageChildren, MultiBind, PartialOrder, Slot, Symbol,
    SyntaxElem,
};

define_language!(
    pub enum CSubset {
        Var(Slot) = "var",
        Num(i64),

        Add(AppliedId, AppliedId) = "add",
        Sub(AppliedId, AppliedId) = "sub",
        Mul(AppliedId, AppliedId) = "mul",
        Div(AppliedId, AppliedId) = "div",
        Mod(AppliedId, AppliedId) = "mod",
        Shl(AppliedId, AppliedId) = "shl",
        Shr(AppliedId, AppliedId) = "shr",
        And(AppliedId, AppliedId) = "and",
        Or(AppliedId, AppliedId) = "or",

        Eq(AppliedId, AppliedId) = "eq",
        Lt(AppliedId, AppliedId) = "lt",
        Gt(AppliedId, AppliedId) = "gt",
        Le(AppliedId, AppliedId) = "le",
        Ge(AppliedId, AppliedId) = "ge",
        Ne(AppliedId, AppliedId) = "ne",

        Assign(AppliedId, AppliedId) = "assign",
        Declare(AppliedId) = "declare",
        Return(AppliedId) = "return",
        ReturnVoid() = "return_void",
        Break() = "break",
        Continue() = "continue",

        If(AppliedId, AppliedId, AppliedId) = "if",
        While(AppliedId, AppliedId) = "while",
        Body(MultiBind<PartialOrder>) = "body",
        Fn(Symbol, AppliedId) = "fn",
        Unit(PartialOrder) = "unit",

        Call(Symbol, Vec<AppliedId>) = "call",
        Str(Symbol) = "str",
    }
);

/// The order of a `Body` node with no bound slots, the only body whose statements can be spliced.
pub(crate) fn splice_order(node: &CSubset) -> Option<&PartialOrder> {
    match node {
        CSubset::Body(body) if body.slots.is_empty() => Some(&body.elem),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::CAnalysis;
    use slotted_egraphs::{EGraph, Id, MultiBind, PartialOrder, Pattern, RecExpr, SlotMap, Symbol};

    fn placeholder() -> AppliedId {
        AppliedId::new(Id(0), SlotMap::new())
    }

    fn occurrences(node: &CSubset) -> usize {
        node.applied_id_occurrences().len()
    }

    fn pair() -> (AppliedId, AppliedId) {
        (placeholder(), placeholder())
    }

    #[test]
    fn comparison_nodes_take_two_children() {
        let nodes = [
            CSubset::Lt(placeholder(), placeholder()),
            CSubset::Gt(placeholder(), placeholder()),
            CSubset::Le(placeholder(), placeholder()),
            CSubset::Ge(placeholder(), placeholder()),
            CSubset::Ne(placeholder(), placeholder()),
        ];
        for node in &nodes {
            assert_eq!(occurrences(node), 2, "{node:?}");
        }
    }

    #[test]
    fn statement_and_compound_arities() {
        let (a, b) = pair();
        assert_eq!(occurrences(&CSubset::Assign(a, b)), 2);
        assert_eq!(occurrences(&CSubset::Declare(placeholder())), 1);
        assert_eq!(occurrences(&CSubset::Return(placeholder())), 1);
        assert_eq!(
            occurrences(&CSubset::If(placeholder(), placeholder(), placeholder())),
            3
        );
        assert_eq!(
            occurrences(&CSubset::While(placeholder(), placeholder())),
            2
        );
    }

    #[test]
    fn leaf_statements_have_no_children() {
        assert_eq!(occurrences(&CSubset::ReturnVoid()), 0);
        assert_eq!(occurrences(&CSubset::Break()), 0);
        assert_eq!(occurrences(&CSubset::Continue()), 0);
    }

    #[test]
    fn call_children_are_its_arguments() {
        let g = Symbol::from("g");
        assert_eq!(occurrences(&CSubset::Call(g, vec![placeholder(); 3])), 3);
        assert_eq!(occurrences(&CSubset::Call(g, vec![])), 0);
        assert_ne!(
            CSubset::Call(Symbol::from("g"), vec![placeholder()]),
            CSubset::Call(Symbol::from("h"), vec![placeholder()])
        );
    }

    #[test]
    fn body_children_are_the_orders_elements() {
        let order = PartialOrder::new(vec![placeholder(); 3], vec![(0, 1)]);
        let body = CSubset::Body(MultiBind {
            slots: vec![],
            elem: order,
        });
        assert_eq!(occurrences(&body), 3);
    }

    #[test]
    fn splice_order_skips_a_body_with_slots() {
        let order = PartialOrder::new(vec![placeholder(); 2], vec![(0, 1)]);
        let plain = CSubset::Body(MultiBind { slots: vec![], elem: order.clone() });
        let bound = CSubset::Body(MultiBind { slots: vec![Slot::fresh()], elem: order });
        assert!(splice_order(&plain).is_some());
        assert!(splice_order(&bound).is_none());
        assert!(splice_order(&CSubset::Return(placeholder())).is_none());
    }

    #[test]
    fn a_function_has_its_body_as_the_only_child_and_its_name_as_identity() {
        let f = CSubset::Fn(Symbol::from("f"), placeholder());
        assert_eq!(occurrences(&f), 1);
        assert_ne!(f, CSubset::Fn(Symbol::from("g"), placeholder()));
    }

    #[test]
    fn unit_children_are_its_functions() {
        let order = PartialOrder::new(vec![placeholder(); 3], vec![]);
        assert_eq!(occurrences(&CSubset::Unit(order)), 3);
    }

    #[test]
    fn a_unit_has_no_order_between_its_functions() {
        let order = PartialOrder::new(vec![placeholder(); 3], vec![]);
        match CSubset::Unit(order) {
            CSubset::Unit(po) => assert!(po.order.is_empty()),
            other => panic!("expected Unit, got {other:?}"),
        }
    }

    #[test]
    fn leaf_statements_round_trip_through_syntax() {
        for text in ["(break)", "(continue)", "(return_void)"] {
            let parsed = RecExpr::<CSubset>::parse(text).expect(text);
            let printed = parsed.to_string();
            let reparsed = RecExpr::<CSubset>::parse(&printed).expect(&printed);
            assert_eq!(reparsed.to_string(), printed);
        }
    }

    #[test]
    fn bodies_round_trip_through_syntax() {
        let cases: [(&str, &[&str]); 3] = [
            ("(body)", &[]),
            ("(body (break))", &["break"]),
            ("(body (break) (continue))", &["break", "continue"]),
        ];
        for (text, children) in cases {
            let printed = RecExpr::<CSubset>::parse(text).expect(text).to_string();
            let reparsed = RecExpr::<CSubset>::parse(&printed).expect(&printed);
            assert_eq!(reparsed.to_string(), printed);
            for child in children {
                assert!(printed.contains(child), "{text} lost {child}: {printed}");
            }
        }
    }

    #[test]
    fn a_body_pattern_cannot_carry_edges() {
        assert!(Pattern::<CSubset>::parse("(body (break) (continue) 0 < 1)").is_err())
    }

    #[test]
    fn const_folding_ignores_the_new_nodes() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let expr = RecExpr::<CSubset>::parse("(lt 1 2)").unwrap();
        let id = eg.add_expr(expr);
        assert_eq!(eg.analysis_data(id.id).0, None);
    }
}
