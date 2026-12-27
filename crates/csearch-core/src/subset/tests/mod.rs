use std::collections::BTreeSet;

use super::deps::{dependencies_of, order_of, Dependencies, Order};
use super::lower::{lower_expression, lower_function, Lowered, Names, UnsupportedError};
use super::lower::{lower_translation_unit, LoweredUnit};
use super::memory::MemoryFacts;
use super::summary::{of_statement, NameSet, Summary};

use crate::analysis::CAnalysis;
use crate::cast::{ExprKind, Expression, Function, Identifier, StmtKind, TranslationUnit};
use crate::lang::CSubset;
use crate::translate::build_translation_unit;
use crate::source_rewrite::rewrite_source;
use crate::span::{Span, SpanTree};

use slotted_egraphs::{EGraph, MultiBind, PartialOrder, RecExpr, Slot, Symbol};

mod deps;

mod memory;

mod summary;

mod lower_tu;

mod lower_expr;

mod lower_stmts;

mod lower_body;

mod lower_fn;

mod binders;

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

/// Translates `src` after the source rewrite, with no constant folding.
fn rewritten_unit(src: &str) -> TranslationUnit {
    build_translation_unit(&rewrite_source(src).text)
}

fn function_of(src: &str) -> Function {
    let unit = rewritten_unit(src);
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
    let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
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
    let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
    let ids = srcs
        .iter()
        .map(|src| {
            let (re, _) = lowered_fn(src);
            eg.add_expr(re.children[0].clone())
        })
        .collect();
    (eg, ids)
}

fn assert_same_shape(re: &RecExpr<CSubset>, tree: &SpanTree) {
    assert_eq!(re.children.len(), tree.children.len());
    for (child, subtree) in re.children.iter().zip(&tree.children) {
        assert_same_shape(child, subtree);
    }
}
