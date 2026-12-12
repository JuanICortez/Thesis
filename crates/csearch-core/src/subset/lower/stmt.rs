//! Lowering of CAst statements, bodies and functions.

use slotted_egraphs::{MultiBind, PartialOrder, Slot, Symbol};

use super::build::{assemble, placeholder, Lowered, Names};
use super::expr::lower_expression;
use super::UnsupportedError;
use crate::cast::{Compound, Function, Identifier, Statement, StmtKind};
use crate::lang::CSubset;
use crate::span::Span;
use crate::subset::deps::{dependencies_of, Dependencies};

fn unsupported(kind: &str, span: Span) -> UnsupportedError {
    UnsupportedError {
        kind: kind.to_string(),
        span,
    }
}

/// Lowers `function` into an `Fn` over its `Body`, with a `SpanTree` of the same shape.
pub fn lower_function(function: &Function) -> Result<Lowered, UnsupportedError> {
    lower_function_named(function).map(|(lowered, _)| lowered)
}

/// Like `lower_function`, also returning each name the function used with its slot, in first-use order.
pub fn lower_function_named(
    function: &Function,
) -> Result<(Lowered, Vec<(Slot, Identifier)>), UnsupportedError> {
    let mut names = Names::new();
    for param in &function.params {
        names.slot(param);
    }
    let dependencies = dependencies_of(function);
    let body = lower_body(&function.body, &dependencies, &mut names, true)?;
    let node = CSubset::Fn(Symbol::from(function.name.0.as_str()), placeholder());
    Ok((assemble(node, function.span, vec![body]), names.binders()))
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
