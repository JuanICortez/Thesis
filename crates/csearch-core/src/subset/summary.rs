//! The statement summary: which variables a statement reads and writes, and
//! whether it is an effect, anywhere inside it.
//!
//! The dependency sweep orders statements by these summaries, and a compound
//! statement is one node there. Plain CAst analysis — no e-graph is involved.
//!
//! This is a flow-insensitive may-read / may-write summary: one syntactic pass,
//! no fixpoint, over-approximating to "everything" on anything it cannot see into.

use std::collections::HashSet;

use crate::cast::{Compound, ExprKind, Expression, Identifier, Statement, StmtKind};

/// A set of variable names, or every name at all once something opaque is met.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameSet {
    names: HashSet<Identifier>,
    everything: bool,
}

impl NameSet {
    /// Whether `name` is in the set. Always true for an unbounded set.
    pub fn contains(&self, name: &Identifier) -> bool {
        self.everything || self.names.contains(name)
    }

    /// The names recorded one by one. Excludes whatever `is_unbounded` implies.
    pub fn names(&self) -> impl Iterator<Item = &Identifier> {
        self.names.iter()
    }

    /// Whether the set stands for every variable in scope.
    pub fn is_unbounded(&self) -> bool {
        self.everything
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.everything
    }

    fn insert(&mut self, name: &Identifier) {
        self.names.insert(name.clone());
    }

    fn make_unbounded(&mut self) {
        self.everything = true;
    }

    fn union(&mut self, other: &NameSet) {
        self.names.extend(other.names.iter().cloned());
        self.everything |= other.everything;
    }
}

/// What a statement may read, what it may write, and whether it is an effect
/// (a call, a `return`, or something unmodelled).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub reads: NameSet,
    pub writes: NameSet,
    pub effect: bool,
}

impl Summary {
    fn merge(&mut self, other: &Summary) {
        self.reads.union(&other.reads);
        self.writes.union(&other.writes);
        self.effect |= other.effect;
    }

    fn touch_everything(&mut self) {
        self.reads.make_unbounded();
        self.writes.make_unbounded();
        self.effect = true;
    }
}

/// The summary of every statement in `compound`, nested ones included.
pub fn of_compound(compound: &Compound) -> Summary {
    let mut out = Summary::default();
    walk_compound(compound, &mut out);
    out
}

/// The summary of `statement`, nested statements included.
pub fn of_statement(statement: &Statement) -> Summary {
    let mut out = Summary::default();
    walk_statement(statement, &mut out);
    out
}

fn walk_compound(compound: &Compound, out: &mut Summary) {
    for statement in &compound.statements {
        walk_statement(statement, out);
    }
}

fn walk_statement(statement: &Statement, out: &mut Summary) {
    match &statement.kind {
        StmtKind::Declaration { name, value } => {
            if let Some(value) = value {
                walk_expression(value, out);
            }
            record_declaration(name, value.is_some(), out);
        }
        StmtKind::Assign { lhs, rhs } => {
            record_target(lhs, false, out);
            walk_expression(rhs, out);
        }
        StmtKind::CompoundAssign { lhs, rhs, .. } => {
            record_target(lhs, true, out);
            walk_expression(rhs, out);
        }
        StmtKind::IncDec { target, .. } => record_target(target, true, out),
        StmtKind::ExprStmt(expression) => walk_expression(expression, out),
        StmtKind::Return(value) => {
            out.effect = true;
            if let Some(value) = value {
                walk_expression(value, out);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
        StmtKind::If { .. }
        | StmtKind::While { .. }
        | StmtKind::DoWhile { .. }
        | StmtKind::For { .. } => {
            // A conditional write lets the old value flow through, so a
            // compound also reads what it may write.
            let mut inner = Summary::default();
            walk_compound_statement(statement, &mut inner);
            inner.reads.union(&inner.writes.clone());
            out.merge(&inner);
        }
        // Whatever it holds is invisible, so it may read and write anything.
        StmtKind::Unsupported { .. } => out.touch_everything(),
    }
}

fn walk_compound_statement(statement: &Statement, out: &mut Summary) {
    match &statement.kind {
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            walk_expression(condition, out);
            walk_compound(then_branch, out);
            if let Some(else_branch) = else_branch {
                walk_compound(else_branch, out);
            }
        }
        StmtKind::While { condition, body } | StmtKind::DoWhile { body, condition } => {
            walk_expression(condition, out);
            walk_compound(body, out);
        }
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => {
            for statement in init {
                walk_statement(statement, out);
            }
            if let Some(condition) = condition {
                walk_expression(condition, out);
            }
            for statement in step {
                walk_statement(statement, out);
            }
            walk_compound(body, out);
        }
        _ => unreachable!("only compound statements are passed here"),
    }
}

fn walk_expression(expression: &Expression, out: &mut Summary) {
    match &expression.kind {
        ExprKind::Variable(name) => out.reads.insert(name),
        ExprKind::Call { args, .. } => {
            out.effect = true;
            for arg in args {
                walk_expression(arg, out);
            }
        }
        ExprKind::BinaryOp { lhs, rhs, .. } => {
            walk_expression(lhs, out);
            walk_expression(rhs, out);
        }
        ExprKind::AddrOf(inner) | ExprKind::Deref(inner) => {
            walk_expression(inner, out);
            out.touch_everything();
        }
        ExprKind::Unsupported { .. } => out.touch_everything(),
        ExprKind::Int(_) | ExprKind::String(_) => {}
    }
}

/// Records the assignment target `target`, and also reads it when `reads_it`.
/// One that is not a bare variable (`*p`, `a[i]`) may alias anything.
fn record_target(target: &Expression, reads_it: bool, out: &mut Summary) {
    match &target.kind {
        ExprKind::Variable(name) => {
            out.writes.insert(name);
            if reads_it {
                out.reads.insert(name);
            }
        }
        _ => {
            out.reads.make_unbounded();
            out.writes.make_unbounded();
        }
    }
}

/// Records what declaring `name` contributes to the summary.
fn record_declaration(name: &Identifier, has_initializer: bool, out: &mut Summary) {
    if has_initializer {
        out.writes.insert(name);
    }
}
