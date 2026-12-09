//! Stage-3 lowering: a normalized CAst function into a `RecExpr<CSubset>` and a
//! `SpanTree` with the same shape.

use std::collections::HashMap;
use std::vec;

use slotted_egraphs::{
    AppliedId, Id, MultiBind, PartialOrder, RecExpr, Slot, SlotMap, Symbol,
};

use super::deps::{dependencies_of, Dependencies};
use crate::cast::{
    BinOp, Compound, ExprKind, Expression, Function, Identifier, Statement, StmtKind,
};
use crate::lang::CSubset::{self};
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

pub(super) fn placeholder() -> AppliedId {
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
    (
        RecExpr {
            node,
            children: exprs,
        },
        tree,
    )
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
        ExprKind::String(s) => Ok(assemble(
            CSubset::Str(Symbol::from(s.as_str())),
            span,
            vec![],
        )),
        ExprKind::BinaryOp { op, lhs, rhs } => {
            let lhs = lower_expression(lhs, names)?;
            let rhs = lower_expression(rhs, names)?;
            Ok(binary(op, lhs, rhs, span))
        }
        ExprKind::Call { callee, args } => {
            let args = args
                .iter()
                .map(|arg| lower_expression(arg, names))
                .collect::<Result<Vec<Lowered>, UnsupportedError>>()?;
            let node = CSubset::Call(
                Symbol::from(callee.0.as_str()),
                vec![placeholder(); args.len()],
            );
            Ok(assemble(node, span, args))
        }
        ExprKind::Unsupported { kind } => Err(UnsupportedError {
            kind: kind.clone(),
            span,
        }),
    }
}

fn unsupported(kind: &str, span: Span) -> UnsupportedError {
    UnsupportedError {
        kind: kind.to_string(),
        span,
    }
}

/// Lowers `function` into an `Fn` over its `Body`, with a `SpanTree` of the same shape.
pub fn lower_function(function: &Function) -> Result<Lowered, UnsupportedError> {
    let mut names = Names::new();
    for param in &function.params {
        names.slot(param);
    }
    let dependencies = dependencies_of(function);
    let body = lower_body(&function.body, &dependencies, &mut names, true)?;
    let node = CSubset::Fn(Symbol::from(function.name.0.as_str()), placeholder());
    Ok(assemble(node, function.span, vec![body]))
}

/// Lowers a compound into a `Body` whose order is `dependencies.order`.
///
/// `binds_names` makes it bind every name seen so far: true for a function's body only.
fn lower_body(
    compound: &Compound,
    dependencies: &Dependencies,
    names: &mut Names,
    binds_names: bool,
) -> Result<Lowered, UnsupportedError> {
    let statements = compound
        .statements
        .iter()
        .zip(&dependencies.children)
        .map(|(statement, nested)| lower_statement(statement, nested, names))
        .collect::<Result<Vec<Lowered>, UnsupportedError>>()?;

    let edges = dependencies.order.edges.iter().copied().collect();
    let order = PartialOrder::new(vec![placeholder(); statements.len()], edges);
    let slots = if binds_names {
        names.slots()
    } else {
        Vec::new()
    };
    let node = CSubset::Body(MultiBind { slots, elem: order });
    Ok(assemble(node, compound.span, statements))
}

/// An `else` that was not written: a body with no statements and no order.
fn empty_body(span: Span) -> Lowered {
    let order = PartialOrder::new(Vec::new(), Vec::new());
    let node = CSubset::Body(MultiBind {
        slots: Vec::new(),
        elem: order,
    });
    assemble(node, span, vec![])
}

/// Lowers one statement; `nested` holds the dependencies of the bodies it contains,
/// in order (an `if`'s then and else, or a loop's body).
fn lower_statement(
    statement: &Statement,
    nested: &[Dependencies],
    names: &mut Names,
) -> Result<Lowered, UnsupportedError> {
    let span = statement.span;
    match &statement.kind {
        StmtKind::Break => Ok(assemble(CSubset::Break(), span, vec![])),
        StmtKind::Continue => Ok(assemble(CSubset::Continue(), span, vec![])),

        StmtKind::Unsupported { kind } => Err(unsupported(kind, span)),
        StmtKind::CompoundAssign { .. } => Err(unsupported("compound_assign", span)),
        StmtKind::IncDec { .. } => Err(unsupported("incdec", span)),
        StmtKind::DoWhile { .. } => Err(unsupported("do_while", span)),
        StmtKind::For { .. } => Err(unsupported("for", span)),

        // TODO(human): map these six statements; helpers above: `lower_expression`,
        // `lower_body(.., false)`, `empty_body`, `assemble`, `names.slot`.
        StmtKind::Assign { lhs, rhs } => {
            let node = CSubset::Assign(placeholder(), placeholder());
            Ok(assemble(
                node,
                span,
                vec![lower_expression(lhs, names)?, lower_expression(rhs, names)?],
            ))
        }
        StmtKind::ExprStmt(expr) => lower_expression(expr, names),

        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let cond = lower_expression(condition, names)?;
            let then_body = lower_body(then_branch, &nested[0], names, false)?;
            let else_body = match else_branch {
                Some(compound) => lower_body(compound, &nested[1], names, false)?,
                None => empty_body(span),
            };

            Ok(assemble(
                CSubset::If(placeholder(), placeholder(), placeholder()),
                span,
                vec![cond, then_body, else_body],
            ))
        }

        StmtKind::While { condition, body } => {
            let cond = lower_expression(condition, names)?;
            let body = lower_body(body, &nested[0], names, false)?;

            Ok(assemble(
                CSubset::While(placeholder(), placeholder()),
                span,
                vec![cond, body],
            ))
        }

        StmtKind::Return(value) => {
            if let Some(val) = value {
                Ok(assemble(
                    CSubset::Return(placeholder()),
                    span,
                    vec![lower_expression(val, names)?],
                ))
            } else {
                Ok(assemble(CSubset::ReturnVoid(), span, vec![]))
            }
        }

        StmtKind::Declaration { name, value } => {
            let declared = assemble(CSubset::Var(names.slot(name)), span, vec![]);

            if let Some(expression) = value {
                Ok(assemble(
                    CSubset::Assign(placeholder(), placeholder()),
                    span,
                    vec![declared, lower_expression(expression, names)?],
                ))
            } else {
                Ok(assemble(
                    CSubset::Declare(placeholder()),
                    span,
                    vec![declared],
                ))
            }
        }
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
        assert_ne!(
            slot_of(&different.children[0]),
            slot_of(&different.children[1])
        );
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

    // ---- Task 3: statements, bodies, lower_function ----

    use crate::cast::Function;
    use crate::normalize::normalize;
    use slotted_egraphs::{EGraph, MultiBind, PartialOrder};
    use std::collections::BTreeSet;

    use crate::analysis::CAnalysis;

    fn function_of(src: &str) -> Function {
        let unit = normalize(build_translation_unit(src));
        let function = unit.functions().next().expect("one function").clone();
        function
    }

    fn function_lowered(src: &str) -> Result<Lowered, UnsupportedError> {
        lower_function(&function_of(src))
    }

    fn lowered_fn(src: &str) -> Lowered {
        function_lowered(src).expect("lowers")
    }

    fn body(re: &RecExpr<CSubset>) -> &RecExpr<CSubset> {
        assert!(matches!(re.node, CSubset::Fn(..)), "{:?}", re.node);
        &re.children[0]
    }

    fn multi_bind(re: &RecExpr<CSubset>) -> &MultiBind<PartialOrder> {
        match &re.node {
            CSubset::Body(mb) => mb,
            other => panic!("expected Body, got {other:?}"),
        }
    }

    fn pairs(re: &RecExpr<CSubset>) -> BTreeSet<(usize, usize)> {
        multi_bind(re)
            .elem
            .order
            .iter()
            .map(|o| (o.before, o.after))
            .collect()
    }

    fn add_all(srcs: &[&str]) -> (EGraph<CSubset, CAnalysis>, Vec<slotted_egraphs::AppliedId>) {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis);
        let ids = srcs
            .iter()
            .map(|src| {
                let (re, _) = lowered_fn(src);
                eg.add_expr(re)
            })
            .collect();
        (eg, ids)
    }

    fn add_bodies(srcs: &[&str]) -> (EGraph<CSubset, CAnalysis>, Vec<slotted_egraphs::AppliedId>) {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis);
        let ids = srcs
            .iter()
            .map(|src| {
                let (re, _) = lowered_fn(src);
                eg.add_expr(re.children[0].clone())
            })
            .collect();
        (eg, ids)
    }

    #[test]
    fn the_order_holds_the_closure_of_the_direct_edges() {
        let (re, _) = lowered_fn("int f(int x, int y) { x = 1; y = x; x = 2; return y; }");
        let expected: BTreeSet<_> = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3)].into();
        assert_eq!(pairs(body(&re)), expected);
    }

    #[test]
    fn renamed_functions_are_the_same_class_in_their_bodies() {
        let (eg, ids) = add_bodies(&[
            "int f(int a) { a = a + 1; return a; }",
            "int g(int b) { b = b + 1; return b; }",
        ]);
        assert!(eg.eq(&ids[0], &ids[1]));
        let (eg, roots) = add_all(&[
            "int f(int a) { a = a + 1; return a; }",
            "int g(int b) { b = b + 1; return b; }",
        ]);
        assert!(!eg.eq(&roots[0], &roots[1]), "the names are identity");
    }

    #[test]
    fn same_name_and_equal_bodies_are_the_same_function() {
        let (eg, ids) = add_all(&[
            "int f(int a) { a = a + 1; return a; }",
            "int f(int b) { b = b + 1; return b; }",
        ]);
        assert!(eg.eq(&ids[0], &ids[1]));
    }

    #[test]
    fn different_bodies_are_different_classes() {
        let (eg, ids) = add_bodies(&[
            "int f(int a) { a = a + 1; return a; }",
            "int f(int a) { a = a - 1; return a; }",
        ]);
        assert!(!eg.eq(&ids[0], &ids[1]));
    }

    #[test]
    fn every_name_is_bound_once() {
        let (re, _) = lowered_fn("int f(int x, int y) { int t = x; y = t; return y; }");
        assert_eq!(multi_bind(body(&re)).slots.len(), 3);
    }

    #[test]
    fn a_declaration_with_a_value_is_an_assign_and_without_is_declare() {
        let (with, _) = lowered_fn("int f(int x) { int y = 1; return y; }");
        assert!(matches!(body(&with).children[0].node, CSubset::Assign(..)));
        let (without, _) = lowered_fn("int f(int x) { int y; y = 1; return y; }");
        assert!(matches!(
            body(&without).children[0].node,
            CSubset::Declare(..)
        ));
    }

    #[test]
    fn an_expression_statement_is_its_expression() {
        let (re, _) = lowered_fn("int f(int x) { g(x); return 0; }");
        assert!(matches!(body(&re).children[0].node, CSubset::Call(..)));
    }

    #[test]
    fn an_if_without_else_has_an_empty_else_body() {
        let (re, _) = lowered_fn("int f(int x) { if (x) { x = 1; } return x; }");
        let if_node = &body(&re).children[0];
        assert!(matches!(if_node.node, CSubset::If(..)));
        let else_body = &if_node.children[2];
        assert!(multi_bind(else_body).elem.elements.is_empty());
        assert!(else_body.children.is_empty());
    }

    #[test]
    fn a_while_body_uses_its_own_edges() {
        let (re, _) = lowered_fn("int f(int n, int y) { while (n) { y = n; n = 0; } return y; }");
        let while_node = &body(&re).children[0];
        assert!(matches!(while_node.node, CSubset::While(..)));
        assert_eq!(pairs(&while_node.children[1]), [(0, 1)].into());
    }

    #[test]
    fn unsupported_and_unnormalized_constructs_are_errors() {
        let function = function_of("int f(int x) { goto end; return x; }");
        let err = lower_function(&function).unwrap_err();
        assert_eq!(err.span, function.body.statements[0].span);

        let raw = build_translation_unit("int f(int n) { for (;;) { n = 1; } return n; }");
        let err = lower_function(raw.functions().next().unwrap()).unwrap_err();
        assert_eq!(err.kind, "for");
    }

    #[test]
    fn the_span_tree_mirrors_the_whole_function() {
        let function = function_of("int f(int n) { while (n) { if (n) { n = 0; } } return n; }");
        let (re, tree) = lower_function(&function).unwrap();
        assert_same_shape(&re, &tree);
        assert_eq!(tree.span, function.span);
        assert_eq!(tree.children[0].span, function.body.span);
    }

    #[test]
    fn an_empty_function_has_an_empty_body() {
        let (re, _) = lowered_fn("int f(void) { }");
        let b = body(&re);
        assert!(multi_bind(b).elem.elements.is_empty());
        assert!(pairs(b).is_empty());
    }

    #[test]
    fn a_nested_declaration_of_a_parameters_name_is_one_slot() {
        let (re, _) = lowered_fn("int f(int x) { if (x) { int x = 1; } return x; }");
        assert_eq!(multi_bind(body(&re)).slots.len(), 1);
    }

    #[test]
    fn an_absent_else_equals_an_empty_else() {
        let (eg, ids) = add_bodies(&[
            "int f(int c, int x) { if (c) { x = 1; } return x; }",
            "int f(int c, int x) { if (c) { x = 1; } else { } return x; }",
        ]);
        assert!(eg.eq(&ids[0], &ids[1]));
    }

    #[test]
    fn a_call_with_no_arguments_has_no_children() {
        let (re, _) = lowered_fn("int f(int x) { g(); return 0; }");
        let call = &body(&re).children[0];
        assert!(matches!(&call.node, CSubset::Call(c, _) if *c == Symbol::from("g")));
        assert!(call.children.is_empty());
    }

    #[test]
    fn a_negative_literal_is_a_negative_num() {
        let (re, _) = lowered_fn("int f(void) { return -5; }");
        let ret = &body(&re).children[0];
        assert!(matches!(ret.node, CSubset::Return(..)));
        assert!(matches!(ret.children[0].node, CSubset::Num(-5)));
    }

    #[test]
    fn nested_bodies_get_their_own_edges() {
        let (re, _) = lowered_fn(
            "int f(int n, int a, int b) { while (n) { if (n) { while (n) { a = b; b = 1; } } } return a; }",
        );
        let outer_body = &body(&re).children[0].children[1];
        let if_node = &outer_body.children[0];
        let then_body = &if_node.children[1];
        let inner_body = &then_body.children[0].children[1];
        assert!(pairs(outer_body).is_empty());
        assert!(pairs(then_body).is_empty());
        assert_eq!(pairs(inner_body), [(0, 1)].into());
    }
}
