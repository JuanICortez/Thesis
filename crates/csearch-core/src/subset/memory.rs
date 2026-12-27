//! Per-function facts about memory: which variables have their address taken, which names are
//! dereferenced, and which of them are arrays.

use std::collections::HashSet;

use crate::cast::walk::leaves;
use crate::cast::{
    Compound, ExprKind, Expression, Function, Identifier, Statement, StmtKind, Storage,
    StorageTable,
};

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
    /// Variables that appear in a dereference operand, every array and every stable pointer parameter.
    pub bases: HashSet<Identifier>,
    storage: StorageTable,
    /// Pointer parameters the function never assigns nor takes the address of.
    stable: HashSet<Identifier>,
}

impl MemoryFacts {
    /// Collects the facts of `function` in one walk over its body.
    pub fn of_function(function: &Function) -> MemoryFacts {
        let mut facts = MemoryFacts {
            storage: function.storage.clone(),
            ..MemoryFacts::default()
        };

        let arrays: Vec<Identifier> = function
            .storage
            .iter()
            .filter(|(_, s)| s.dim().is_some())
            .map(|(n, _)| n.clone())
            .collect();
        facts.bases.extend(arrays);

        let mut assigned = HashSet::new();

        facts.walk_compound(&function.body, &mut assigned);

        facts.stable = function
            .params
            .iter()
            .filter(|p| {
                facts.storage_of(p) == Some(Storage::Pointer)
                    && !assigned.contains(*p)
                    && !facts.cells.contains(*p)
            })
            .cloned()
            .collect();

        facts.bases.extend(facts.stable.iter().cloned());

        facts
    }

    /// True when `name` is a pointer parameter that is never reassigned, so what it points to is
    /// taken to be its own memory, apart from every other parameter's and every local.
    pub fn is_stable_pointer(&self, name: &Identifier) -> bool {
        self.stable.contains(name)
    }

    /// The dimensions of the memory behind `name` when it names one region: an array, or a stable pointer.
    fn region_dimension(&self, name: &Identifier) -> Option<usize> {
        if self.is_stable_pointer(name) {
            Some(1)
        } else {
            self.storage_of(name).and_then(Storage::dim)
        }
    }

    /// The storage kind a declarator gave `name`, if the function declares it.
    pub fn storage_of(&self, name: &Identifier) -> Option<Storage> {
        self.storage.get(name).copied()
    }

    /// True when `name` is an array.
    pub fn is_region(&self, name: &Identifier) -> bool {
        self.storage_of(name).and_then(Storage::dim).is_some()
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
            let Some(here) = self.leaf_address(leaf) else {
                continue;
            };
            if found.replace(here).is_some() {
                return None;
            }
        }
        found
    }

    /// The region a single leaf addresses: an array name, or an element that is itself a sub-array.
    fn leaf_address(&self, leaf: &Expression) -> Option<(Identifier, usize)> {
        match &leaf.kind {
            ExprKind::Variable(name) if self.region_dimension(name).is_some() => {
                Some((name.clone(), 0))
            }
            ExprKind::Deref(inner) => {
                let (region, level) = self.address_into(inner)?;
                let rank = self.region_dimension(&region)?;
                (level + 1 < rank).then_some((region, level + 1))
            }
            _ => None,
        }
    }

    fn walk_compound(&mut self, compound: &Compound, assigned: &mut HashSet<Identifier>) {
        compound
            .statements
            .iter()
            .for_each(|s| self.walk_statement(s, assigned));
    }

    /// Records into `assigned` every variable the statement assigns or declares.
    fn walk_statement(&mut self, statement: &Statement, assigned: &mut HashSet<Identifier>) {
        match &statement.kind {
            StmtKind::Declaration { name, value } => {
                assigned.insert(name.clone());
                value.iter().for_each(|e| self.walk_expression(e));
            }
            StmtKind::Assign { lhs, rhs } | StmtKind::CompoundAssign { lhs, rhs, .. } => {
                if let ExprKind::Variable(name) = &lhs.kind {
                    assigned.insert(name.clone());
                }
                self.walk_expression(lhs);
                self.walk_expression(rhs);
            }
            StmtKind::IncDec { target, .. } => {
                if let ExprKind::Variable(name) = &target.kind {
                    assigned.insert(name.clone());
                }
                self.walk_expression(target);
            }
            StmtKind::ExprStmt(target) => self.walk_expression(target),
            StmtKind::Return(value) => value.iter().for_each(|e| self.walk_expression(e)),
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.walk_expression(condition);
                self.walk_compound(then_branch, assigned);
                else_branch
                    .iter()
                    .for_each(|b| self.walk_compound(b, assigned));
            }
            StmtKind::For {
                init,
                condition,
                step,
                body,
            } => {
                init.iter().for_each(|s| self.walk_statement(s, assigned));
                condition.iter().for_each(|e| self.walk_expression(e));
                step.iter().for_each(|s| self.walk_statement(s, assigned));
                self.walk_compound(body, assigned);
            }
            StmtKind::While { condition, body } | StmtKind::DoWhile { body, condition } => {
                self.walk_expression(condition);
                self.walk_compound(body, assigned);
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
            ExprKind::Neg(inner) | ExprKind::Not(inner) => self.walk_expression(inner),
            ExprKind::Ternary { condition, if_true, if_false } => {
                self.walk_expression(condition);
                self.walk_expression(if_true);
                self.walk_expression(if_false);
            }
            ExprKind::BinaryOp { lhs, rhs, .. } => {
                self.walk_expression(lhs);
                self.walk_expression(rhs);
            }
            ExprKind::Call { args, .. } => args.iter().for_each(|a| self.walk_expression(a)),
            ExprKind::Variable(_)
            | ExprKind::Int(_)
            | ExprKind::String(_)
            | ExprKind::Unsupported { .. } => {}
        }
    }
}
