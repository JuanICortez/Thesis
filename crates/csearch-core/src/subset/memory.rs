//! Per-function facts about memory: which variables have their address taken, which names are
//! dereferenced, and which of them are arrays.

use std::collections::{HashMap, HashSet};

use crate::cast::{BinOp, Compound, ExprKind, Expression, Function, Identifier, Statement, StmtKind, Storage};

/// How the operand of a dereference is addressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// An element of the array named here.
    Region(Identifier),
    /// Memory the function cannot name.
    Pointer,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryFacts {
    /// Variables whose address is taken with `&x`.
    pub cells: HashSet<Identifier>,
    /// Variables that appear in a dereference operand, and every array.
    pub bases: HashSet<Identifier>,
    storage: HashMap<Identifier, Storage>,
}

impl MemoryFacts {
    /// Collects the facts of `function` in one walk over its body.
    pub fn of_function(function: &Function) -> MemoryFacts {
        let mut facts = MemoryFacts { storage: function.storage.clone(), ..MemoryFacts::default() };
        let arrays: Vec<Identifier> =
            function.storage.iter().filter(|(_, s)| matches!(s, Storage::Array(_))).map(|(n, _)| n.clone()).collect();
        facts.bases.extend(arrays);
        facts.walk_compound(&function.body);
        facts
    }

    /// The storage kind a declarator gave `name`, if the function declares it.
    pub fn storage_of(&self, name: &Identifier) -> Option<Storage> {
        self.storage.get(name).copied()
    }

    /// True when `name` is an array.
    pub fn is_region(&self, name: &Identifier) -> bool {
        matches!(self.storage_of(name), Some(Storage::Array(_)))
    }

    /// True when the address of `name` is taken.
    pub fn is_cell(&self, name: &Identifier) -> bool {
        self.cells.contains(name)
    }

    /// How `operand`, the operand of a dereference, is addressed.
    pub fn access(&self, operand: &Expression) -> Access {
        match self.address_into(operand) {
            Some((region, _)) => Access::Region(region),
            None => Access::Pointer,
        }
    }

    /// The region `expression` points into and how many dimensions deep, when exactly one leaf of
    /// its sum is such an address.
    fn address_into(&self, expression: &Expression) -> Option<(Identifier, usize)> {
        let mut found = None;
        for leaf in leaves(expression) {
            let Some(here) = self.leaf_address(leaf) else { continue };
            if found.replace(here).is_some() {
                return None;
            }
        }
        found
    }

    /// The region a single leaf addresses: an array name, or an element that is itself a sub-array.
    fn leaf_address(&self, leaf: &Expression) -> Option<(Identifier, usize)> {
        match &leaf.kind {
            ExprKind::Variable(name) if self.is_region(name) => Some((name.clone(), 0)),
            ExprKind::Deref(inner) => {
                let (region, level) = self.address_into(inner)?;
                let Some(Storage::Array(rank)) = self.storage_of(&region) else { return None };
                (level + 1 < rank).then_some((region, level + 1))
            }
            _ => None,
        }
    }

    fn walk_compound(&mut self, compound: &Compound) {
        compound.statements.iter().for_each(|s| self.walk_statement(s));
    }

    fn walk_statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StmtKind::Declaration { value, .. } => value.iter().for_each(|e| self.walk_expression(e)),
            StmtKind::Assign { lhs, rhs } | StmtKind::CompoundAssign { lhs, rhs, .. } => {
                self.walk_expression(lhs);
                self.walk_expression(rhs);
            }
            StmtKind::IncDec { target, .. } | StmtKind::ExprStmt(target) => self.walk_expression(target),
            StmtKind::Return(value) => value.iter().for_each(|e| self.walk_expression(e)),
            StmtKind::If { condition, then_branch, else_branch } => {
                self.walk_expression(condition);
                self.walk_compound(then_branch);
                else_branch.iter().for_each(|b| self.walk_compound(b));
            }
            StmtKind::For { init, condition, step, body } => {
                init.iter().for_each(|s| self.walk_statement(s));
                condition.iter().for_each(|e| self.walk_expression(e));
                step.iter().for_each(|s| self.walk_statement(s));
                self.walk_compound(body);
            }
            StmtKind::While { condition, body } | StmtKind::DoWhile { body, condition } => {
                self.walk_expression(condition);
                self.walk_compound(body);
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Unsupported { .. } => {}
        }
    }

    fn walk_expression(&mut self, expression: &Expression) {
        match &expression.kind {
            ExprKind::AddrOf(inner) => {
                if let ExprKind::Variable(name) = &inner.kind {
                    self.cells.insert(name.clone());
                }
                self.walk_expression(inner);
            }
            ExprKind::Deref(inner) => {
                for leaf in leaves(inner) {
                    if let ExprKind::Variable(name) = &leaf.kind {
                        self.bases.insert(name.clone());
                    }
                }
                self.walk_expression(inner);
            }
            ExprKind::BinaryOp { lhs, rhs, .. } => {
                self.walk_expression(lhs);
                self.walk_expression(rhs);
            }
            ExprKind::Call { args, .. } => args.iter().for_each(|a| self.walk_expression(a)),
            ExprKind::Variable(_) | ExprKind::Int(_) | ExprKind::String(_) | ExprKind::Unsupported { .. } => {}
        }
    }
}

/// The operands of a chain of `+` and `-`, left to right; any other expression is one leaf.
fn leaves(expression: &Expression) -> Vec<&Expression> {
    match &expression.kind {
        ExprKind::BinaryOp { op: BinOp::Add | BinOp::Sub, lhs, rhs } => {
            let mut all = leaves(lhs);
            all.extend(leaves(rhs));
            all
        }
        _ => vec![expression],
    }
}
