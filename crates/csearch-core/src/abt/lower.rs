//! Stage-3 lowering: a normalized CAst function into a `RecExpr<CSubset>` and a
//! `SpanTree` with the same shape.

use std::collections::HashMap;

use slotted_egraphs::{AppliedId, Id, RecExpr, Slot, SlotMap, Symbol};

use crate::cast::{BinOp, ExprKind, Expression, Identifier};
use crate::lang::CSubset;
use crate::span::{Span, SpanTree};

/// A construct the subset has no node for, with the span it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedError {
    pub kind: String,
    pub span: Span,
}

/// Binds each name of a function to one slot, flat across nested blocks.
pub(super) struct Names {
    slots: HashMap<Identifier, Slot>,
    order: Vec<Slot>,
}

impl Names {
    pub(super) fn new() -> Names {
        Names {
            slots: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// The slot of `name`: a fresh one on first use, the same one afterwards.
    pub(super) fn slot(&mut self, name: &Identifier) -> Slot {
        if let Some(slot) = self.slots.get(name) {
            return *slot;
        }
        let slot = Slot::fresh();
        self.slots.insert(name.clone(), slot);
        self.order.push(slot);
        slot
    }

    /// Every slot handed out so far, in first-use order.
    pub(super) fn slots(&self) -> Vec<Slot> {
        self.order.clone()
    }
}

pub(super) type Lowered = (RecExpr<CSubset>, SpanTree);

fn placeholder() -> AppliedId {
    AppliedId::new(Id(0), SlotMap::new())
}

/// Builds `node` over `children`, which replace its placeholder children in order.
pub(super) fn assemble(node: CSubset, span: Span, children: Vec<Lowered>) -> Lowered {
    let (exprs, trees): (Vec<_>, Vec<_>) = children.into_iter().unzip();
    let tree = if trees.is_empty() {
        SpanTree::leaf(span)
    } else {
        SpanTree::node(span, trees)
    };
    (RecExpr { node, children: exprs }, tree)
}

fn binary(op: &BinOp, lhs: Lowered, rhs: Lowered, span: Span) -> Lowered {
    let (l, r) = (placeholder(), placeholder());
    let node = match op {
        BinOp::Add => CSubset::Add(l, r),
        BinOp::Sub => CSubset::Sub(l, r),
        BinOp::Mul => CSubset::Mul(l, r),
        BinOp::Div => CSubset::Div(l, r),
        BinOp::Lt => CSubset::Lt(l, r),
        BinOp::Gt => CSubset::Gt(l, r),
        BinOp::Le => CSubset::Le(l, r),
        BinOp::Ge => CSubset::Ge(l, r),
        BinOp::Eq => CSubset::Eq(l, r),
        BinOp::Ne => CSubset::Ne(l, r),
    };
    assemble(node, span, vec![lhs, rhs])
}

/// Lowers an expression into `CSubset` nodes, binding its names through `names`.
pub(super) fn lower_expression(
    expression: &Expression,
    names: &mut Names,
) -> Result<Lowered, UnsupportedError> {
    let span = expression.span;
    match &expression.kind {
        ExprKind::Variable(name) => Ok(assemble(CSubset::Var(names.slot(name)), span, vec![])),
        ExprKind::Int(n) => Ok(assemble(CSubset::Num(*n), span, vec![])),
        ExprKind::String(s) => Ok(assemble(CSubset::Str(Symbol::from(s.as_str())), span, vec![])),
        ExprKind::BinaryOp { op, lhs, rhs } => {
            let lhs = lower_expression(lhs, names)?;
            let rhs = lower_expression(rhs, names)?;
            Ok(binary(op, lhs, rhs, span))
        }
        ExprKind::Call { callee, args } => {
            let args = args
                .iter()
                .map(|arg| lower_expression(arg, names))
                .collect::<Result<Vec<_>, _>>()?;
            let node = CSubset::Call(Symbol::from(callee.0.as_str()), vec![placeholder(); args.len()]);
            Ok(assemble(node, span, args))
        }
        ExprKind::Unsupported { kind } => Err(UnsupportedError {
            kind: kind.clone(),
            span,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::{Expression, StmtKind};
    use crate::lower::build_translation_unit;

    fn expression(src: &str) -> Expression {
        let source = format!("int f(int x, int y) {{ return {src}; }}");
        let unit = build_translation_unit(&source);
        let function = unit.functions().next().expect("one function");
        match &function.body.statements[0].kind {
            StmtKind::Return(Some(e)) => e.clone(),
            other => panic!("expected a return with a value, got {other:?}"),
        }
    }

    fn lowered(src: &str) -> Lowered {
        lower_expression(&expression(src), &mut Names::new()).expect("lowers")
    }

    fn slot_of(re: &RecExpr<CSubset>) -> Slot {
        match &re.node {
            CSubset::Var(slot) => *slot,
            other => panic!("expected Var, got {other:?}"),
        }
    }

    #[test]
    fn the_same_name_is_one_slot_and_different_names_differ() {
        let (same, _) = lowered("x + x");
        assert_eq!(slot_of(&same.children[0]), slot_of(&same.children[1]));

        let (different, _) = lowered("x + y");
        assert_ne!(slot_of(&different.children[0]), slot_of(&different.children[1]));
    }

    #[test]
    fn a_binary_op_has_its_operands_as_children() {
        let (re, _) = lowered("x + 1");
        assert!(matches!(re.node, CSubset::Add(..)));
        assert!(matches!(re.children[0].node, CSubset::Var(_)));
        assert!(matches!(re.children[1].node, CSubset::Num(1)));
    }

    #[test]
    fn every_operator_maps_to_its_node() {
        let cases: [(&str, fn(&CSubset) -> bool); 10] = [
            ("x + y", |n| matches!(n, CSubset::Add(..))),
            ("x - y", |n| matches!(n, CSubset::Sub(..))),
            ("x * y", |n| matches!(n, CSubset::Mul(..))),
            ("x / y", |n| matches!(n, CSubset::Div(..))),
            ("x == y", |n| matches!(n, CSubset::Eq(..))),
            ("x < y", |n| matches!(n, CSubset::Lt(..))),
            ("x > y", |n| matches!(n, CSubset::Gt(..))),
            ("x <= y", |n| matches!(n, CSubset::Le(..))),
            ("x >= y", |n| matches!(n, CSubset::Ge(..))),
            ("x != y", |n| matches!(n, CSubset::Ne(..))),
        ];
        for (src, is_expected) in cases {
            let (re, _) = lowered(src);
            assert!(is_expected(&re.node), "{src} lowered to {:?}", re.node);
        }
    }

    #[test]
    fn a_call_keeps_its_callee_and_argument_order() {
        let (re, _) = lowered("g(x, 1)");
        assert!(matches!(&re.node, CSubset::Call(callee, _) if *callee == Symbol::from("g")));
        assert_eq!(re.children.len(), 2);
        assert!(matches!(re.children[0].node, CSubset::Var(_)));
        assert!(matches!(re.children[1].node, CSubset::Num(1)));
    }

    #[test]
    fn a_string_literal_is_a_str_node() {
        // Stage 1 does not model string constants yet, so the expression is built by hand.
        let literal = Expression {
            kind: ExprKind::String("hi".to_string()),
            span: Span::new(3, 7),
        };
        let (re, tree) = lower_expression(&literal, &mut Names::new()).unwrap();
        assert!(matches!(&re.node, CSubset::Str(s) if *s == Symbol::from("hi")));
        assert_eq!(tree.span, literal.span);
    }

    #[test]
    fn an_unsupported_expression_is_an_error_with_its_kind_and_span() {
        let source = expression("x ? 1 : 0");
        let err = lower_expression(&source, &mut Names::new()).unwrap_err();
        assert_eq!(err.span, source.span);
        assert!(!err.kind.is_empty());
    }

    fn assert_same_shape(re: &RecExpr<CSubset>, tree: &SpanTree) {
        assert_eq!(re.children.len(), tree.children.len());
        for (child, subtree) in re.children.iter().zip(&tree.children) {
            assert_same_shape(child, subtree);
        }
    }

    #[test]
    fn the_span_tree_mirrors_the_expression() {
        let source = expression("g(x + 1, y)");
        let (re, tree) = lower_expression(&source, &mut Names::new()).unwrap();
        assert_same_shape(&re, &tree);
        assert_eq!(tree.span, source.span);
    }
}
