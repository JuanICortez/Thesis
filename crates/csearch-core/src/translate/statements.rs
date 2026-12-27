//! Statements: declarations, assignments, branches and loops.

use treecparser::ast::{Kind, Node};
use treecparser::ops::{AssignOp as CAssignOp, UnOp};

use super::ops::{compound_assign_op, inc_dec_op};
use super::{label, span_of, ASTBuilder};
use crate::cast::{Compound, ExprKind, Identifier, Statement, StmtKind};

/// Whether `kind` is an expression, which sits in statement position as an
/// expression statement.
pub(super) fn is_expression(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::ArrayRef { .. }
            | Kind::BinaryOp { .. }
            | Kind::Cast { .. }
            | Kind::CompoundLiteral { .. }
            | Kind::Constant { .. }
            | Kind::ExprList { .. }
            | Kind::FuncCall { .. }
            | Kind::Id { .. }
            | Kind::StructRef { .. }
            | Kind::TernaryOp { .. }
            | Kind::UnaryOp { .. }
    )
}

impl ASTBuilder {
    /// An `if` branch, a loop body, or a function body — a position where the
    /// grammar allows any single statement rather than a block.
    ///
    /// A braceless one becomes a one-statement [`Compound`] carrying that
    /// statement's own span, so the CAst has one shape for both forms. See
    /// [`StmtKind::If`] for why the CAst models these positions this way.
    pub(super) fn build_block(&self, node: &Node) -> Compound {
        match &node.kind {
            Kind::Compound { block_items } => Compound {
                statements: block_items
                    .iter()
                    .flat_map(|item| self.build_statement(item))
                    .collect(),
                span: span_of(node),
            },
            _ => Compound {
                statements: self.build_statement(node),
                span: span_of(node),
            },
        }
    }

    /// A `for` init or step clause. A comma-separated one is an `ExprList`,
    /// which lowers to the sequence of statements it holds.
    pub(super) fn build_clause(&self, node: &Node) -> Vec<Statement> {
        match &node.kind {
            Kind::ExprList { exprs } => exprs
                .iter()
                .flat_map(|expr| self.build_statement(expr))
                .collect(),
            _ => self.build_statement(node),
        }
    }

    pub(super) fn build_statement(&self, node: &Node) -> Vec<Statement> {
        let span = span_of(node);
        match &node.kind {
            Kind::Decl { ty, .. } if has_variable_dimension(ty) => {
                vec![Statement::new(StmtKind::Unsupported { kind: "vla".to_string() }, span)]
            }
            Kind::Decl {
                name: Some(name),
                init,
                ..
            } => vec![Statement::new(
                StmtKind::Declaration {
                    name: Identifier(name.clone()),
                    value: init.as_deref().map(|value| self.build_expression(value)),
                },
                span,
            )],
            Kind::DeclList { decls } => decls
                .iter()
                .flat_map(|decl| self.build_statement(decl))
                .collect(),
            Kind::Return { expr } => vec![Statement::new(
                StmtKind::Return(expr.as_deref().map(|value| self.build_expression(value))),
                span,
            )],
            Kind::If {
                cond,
                iftrue,
                iffalse,
            } => vec![Statement::new(
                StmtKind::If {
                    condition: self.build_expression(cond),
                    then_branch: self.build_block(iftrue),
                    else_branch: iffalse.as_deref().map(|branch| self.build_block(branch)),
                },
                span,
            )],
            Kind::Break => vec![Statement::new(StmtKind::Break, span)],
            Kind::Continue => vec![Statement::new(StmtKind::Continue, span)],
            Kind::DoWhile { cond, stmt } => vec![Statement::new(
                StmtKind::DoWhile {
                    body: self.build_block(stmt),
                    condition: self.build_expression(cond),
                },
                span,
            )],
            Kind::While { cond, stmt } => vec![Statement::new(
                StmtKind::While {
                    condition: self.build_expression(cond),
                    body: self.build_block(stmt),
                },
                span,
            )],
            Kind::For {
                init,
                cond,
                next,
                stmt,
            } => vec![Statement::new(
                StmtKind::For {
                    init: init
                        .as_deref()
                        .map_or_else(Vec::new, |n| self.build_clause(n)),
                    condition: cond.as_deref().map(|cond| self.build_expression(cond)),
                    step: next
                        .as_deref()
                        .map_or_else(Vec::new, |n| self.build_clause(n)),
                    body: self.build_block(stmt),
                },
                span,
            )],
            Kind::Assignment { op, lvalue, rvalue } => {
                vec![self.build_assignment(node, *op, lvalue, rvalue)]
            }
            Kind::UnaryOp {
                op: op @ (UnOp::PreInc | UnOp::PostInc | UnOp::PreDec | UnOp::PostDec),
                expr,
            } => vec![Statement::new(
                StmtKind::IncDec {
                    op: inc_dec_op(*op),
                    target: self.build_expression(expr),
                },
                span,
            )],
            kind if is_expression(kind) => {
                vec![Statement::new(
                    StmtKind::ExprStmt(self.build_expression(node)),
                    span,
                )]
            }
            _ => vec![Statement::new(
                StmtKind::Unsupported { kind: label(node) },
                span,
            )],
        }
    }

    pub(super) fn build_assignment(
        &self,
        node: &Node,
        op: CAssignOp,
        lvalue: &Node,
        rvalue: &Node,
    ) -> Statement {
        let span = span_of(node);

        // `a += b` keeps its operator rather than collapsing into `a = b`.
        // It is *not* desugared here either: that duplicates the lhs, and
        // only stage 2 is allowed to rewrite.
        let target = self.build_expression(lvalue);
        let kind = if !matches!(
            target.kind,
            ExprKind::Variable(_) | ExprKind::Deref(_) | ExprKind::Unsupported { .. }
        ) {
            StmtKind::Unsupported { kind: "assign_target".to_string() }
        } else if op == CAssignOp::Assign {
            StmtKind::Assign {
                lhs: target,
                rhs: self.build_expression(rvalue),
            }
        } else if let Some(op) = compound_assign_op(op) {
            StmtKind::CompoundAssign {
                op,
                lhs: target,
                rhs: self.build_expression(rvalue),
            }
        } else {
            StmtKind::Unsupported { kind: label(node) }
        };
        Statement::new(kind, span)
    }
}

/// True when an array dimension of the declarator `ty` reads a variable, as in `int a[n]`.
fn has_variable_dimension(ty: &Node) -> bool {
    let mut declarator = ty;
    while let Kind::ArrayDecl { ty: inner, dim, .. } = &declarator.kind {
        let mut reads_variable = false;
        if let Some(dim) = dim {
            dim.walk(&mut |n| reads_variable |= matches!(n.kind, Kind::Id { .. }));
        }
        if reads_variable {
            return true;
        }
        declarator = inner;
    }
    false
}
