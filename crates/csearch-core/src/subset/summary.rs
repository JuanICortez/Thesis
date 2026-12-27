//! The statement summary: which variables a statement reads and writes, and
//! whether it is an effect, anywhere inside it.
//!
//! The dependency sweep orders statements by these summaries, and a compound
//! statement is one node there. Plain CAst analysis — no e-graph is involved.
//!
//! This is a flow-insensitive may-read / may-write summary: one syntactic pass,
//! no fixpoint, over-approximating to "everything" on anything it cannot see into.

use std::collections::HashSet;

use super::memory::{Access, MemoryFacts};
use crate::cast::{Compound, ExprKind, Expression, Identifier, Statement, StmtKind, Storage};

/// A set of variable names, or every name at all once something opaque is met.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameSet {
    names: HashSet<Identifier>,
    everything: bool,
    /// Memory reached through a pointer: the sweep expands it to `Unknown`, every cell and every region.
    pointee: bool,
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

    /// Whether the set stands for memory reached through a pointer.
    pub fn is_pointee(&self) -> bool {
        self.pointee
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.everything && !self.pointee
    }

    /// The place standing for the storage behind the array `base`.
    pub fn region_of(base: &Identifier) -> Identifier {
        Identifier(format!("*{}", base.0))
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
        self.pointee |= other.pointee;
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
    of_compound_with(compound, &MemoryFacts::default())
}

/// The summary of `compound`, classifying memory accesses with `facts`.
pub fn of_compound_with(compound: &Compound, facts: &MemoryFacts) -> Summary {
    let mut out = Summary::default();
    walk_compound(compound, facts, &mut out);
    out
}

/// The summary of `statement`, nested statements included.
pub fn of_statement(statement: &Statement) -> Summary {
    of_statement_with(statement, &MemoryFacts::default())
}

/// The summary of `statement`, classifying memory accesses with `facts`.
pub fn of_statement_with(statement: &Statement, facts: &MemoryFacts) -> Summary {
    let mut out = Summary::default();
    walk_statement(statement, facts, &mut out);
    out
}

fn walk_compound(compound: &Compound, facts: &MemoryFacts, out: &mut Summary) {
    for statement in &compound.statements {
        walk_statement(statement, facts, out);
    }
}

fn walk_statement(statement: &Statement, facts: &MemoryFacts, out: &mut Summary) {
    match &statement.kind {
        StmtKind::Declaration { name, value } => {
            if let Some(value) = value {
                walk_expression(value, facts, out);
            }
            record_declaration(name, value.is_some(), facts, out);
        }
        StmtKind::Assign { lhs, rhs } => {
            record_target(lhs, false, facts, out);
            walk_expression(rhs, facts, out);
        }
        StmtKind::CompoundAssign { lhs, rhs, .. } => {
            record_target(lhs, true, facts, out);
            walk_expression(rhs, facts, out);
        }
        StmtKind::IncDec { target, .. } => record_target(target, true, facts, out),
        StmtKind::ExprStmt(expression) => walk_expression(expression, facts, out),
        StmtKind::Return(value) => {
            out.effect = true;
            if let Some(value) = value {
                walk_expression(value, facts, out);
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
            walk_compound_statement(statement, facts, &mut inner);
            inner.reads.union(&inner.writes.clone());
            out.merge(&inner);
        }
        // Whatever it holds is invisible, so it may read and write anything.
        StmtKind::Unsupported { .. } => out.touch_everything(),
    }
}

fn walk_compound_statement(statement: &Statement, facts: &MemoryFacts, out: &mut Summary) {
    match &statement.kind {
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            walk_expression(condition, facts, out);
            walk_compound(then_branch, facts, out);
            if let Some(else_branch) = else_branch {
                walk_compound(else_branch, facts, out);
            }
        }
        StmtKind::While { condition, body } | StmtKind::DoWhile { body, condition } => {
            walk_expression(condition, facts, out);
            walk_compound(body, facts, out);
        }
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => {
            for statement in init {
                walk_statement(statement, facts, out);
            }
            if let Some(condition) = condition {
                walk_expression(condition, facts, out);
            }
            for statement in step {
                walk_statement(statement, facts, out);
            }
            walk_compound(body, facts, out);
        }
        _ => unreachable!("only compound statements are passed here"),
    }
}

/// Marks the memory a dereference of `operand` touches: its region, or every pointee.
fn touch_memory(operand: &Expression, facts: &MemoryFacts, set: &mut NameSet) {
    match facts.access(operand) {
        Access::Region(base) => set.insert(&NameSet::region_of(&base)),
        Access::Pointer => set.pointee = true,
    }
}

fn walk_expression(expression: &Expression, facts: &MemoryFacts, out: &mut Summary) {
    match &expression.kind {
        ExprKind::Variable(name) => out.reads.insert(name),
        ExprKind::Call { args, .. } => {
            out.effect = true;
            for arg in args {
                walk_expression(arg, facts, out);
                classify_argument(arg, facts, out);
            }
        }
        ExprKind::BinaryOp { lhs, rhs, .. } => {
            walk_expression(lhs, facts, out);
            walk_expression(rhs, facts, out);
        }
        ExprKind::Neg(operand) | ExprKind::Not(operand) => walk_expression(operand, facts, out),
        ExprKind::Ternary { condition, if_true, if_false } => {
            walk_expression(condition, facts, out);
            walk_expression(if_true, facts, out);
            walk_expression(if_false, facts, out);
        }
        ExprKind::Deref(operand) => {
            walk_expression(operand, facts, out);
            touch_memory(operand, facts, &mut out.reads);
        }
        // `&*e` is `e` and `&x` reads no memory: only the names in the operand count.
        ExprKind::AddrOf(inner) => match &inner.kind {
            ExprKind::Deref(operand) => walk_expression(operand, facts, out),
            _ => walk_expression(inner, facts, out),
        },
        ExprKind::Unsupported { .. } => out.touch_everything(),
        ExprKind::Int(_) | ExprKind::String(_) => {}
    }
}

/// Records the memory a call argument may let the callee read and write.
fn classify_argument(arg: &Expression, facts: &MemoryFacts, out: &mut Summary) {
    match &arg.kind {
        ExprKind::AddrOf(inner) => match &inner.kind {
            ExprKind::Variable(name) => {
                out.reads.insert(name);
                out.writes.insert(name);
            }
            ExprKind::Deref(operand) => {
                touch_memory(operand, facts, &mut out.reads);
                touch_memory(operand, facts, &mut out.writes);
            }
            _ => {}
        },
        ExprKind::Variable(name) => match facts.storage_of(name) {
            Some(Storage::Scalar) => {}
            Some(Storage::Array(_)) => {
                out.reads.insert(&NameSet::region_of(name));
                out.writes.insert(&NameSet::region_of(name));
            }
            // The callee may follow a stored pointer to anything.
            Some(Storage::PointerArray(_)) => {
                out.reads.insert(&NameSet::region_of(name));
                out.writes.insert(&NameSet::region_of(name));
                touch_every_pointee(out);
            }
            Some(Storage::Pointer) | None if facts.is_stable_pointer(name) => {
                out.reads.insert(&NameSet::region_of(name));
                out.writes.insert(&NameSet::region_of(name));
            }
            Some(Storage::Pointer) | None => touch_every_pointee(out),
        },
        ExprKind::Deref(_) | ExprKind::Call { .. } => touch_every_pointee(out),
        ExprKind::BinaryOp { lhs, rhs, .. } => {
            classify_argument(lhs, facts, out);
            classify_argument(rhs, facts, out);
        }
        // Either branch may be the pointer the callee receives; the condition is only tested.
        ExprKind::Ternary { if_true, if_false, .. } => {
            classify_argument(if_true, facts, out);
            classify_argument(if_false, facts, out);
        }
        // A negation or a logical not yields an integer: no pointer reaches the callee through it.
        ExprKind::Int(_)
        | ExprKind::String(_)
        | ExprKind::Neg(_)
        | ExprKind::Not(_)
        | ExprKind::Unsupported { .. } => {}
    }
}

fn touch_every_pointee(out: &mut Summary) {
    out.reads.pointee = true;
    out.writes.pointee = true;
}

/// Records the assignment target `target`, and also reads it when `reads_it`.
/// A store through a pointer touches its region or every pointee; any other target may alias anything.
fn record_target(target: &Expression, reads_it: bool, facts: &MemoryFacts, out: &mut Summary) {
    match &target.kind {
        ExprKind::Variable(name) => {
            out.writes.insert(name);
            if reads_it {
                out.reads.insert(name);
            }
        }
        ExprKind::Deref(operand) => {
            walk_expression(operand, facts, out);
            touch_memory(operand, facts, &mut out.writes);
            if reads_it {
                touch_memory(operand, facts, &mut out.reads);
            }
        }
        _ => {
            out.reads.make_unbounded();
            out.writes.make_unbounded();
        }
    }
}

/// Records what declaring `name` contributes to the summary.
fn record_declaration(name: &Identifier, has_initializer: bool, facts: &MemoryFacts, out: &mut Summary) {
    if has_initializer {
        out.writes.insert(name);
        if facts.is_region(name) {
            out.writes.insert(&NameSet::region_of(name));
        }
    }
}
