//! The write-set walk: which variables a statement assigns, anywhere inside it.
//!
//! Stage 3 treats a compound statement as one definition site for every
//! variable in its write-set, so the reaching-definitions pass asks this module
//! what to retarget when it enters an `if` or a loop. Plain CAst analysis — no
//! e-graph is involved.
//!
//! This is a flow-insensitive MOD (may-write) summary: one syntactic pass, no
//! fixpoint, over-approximating to "everything" on anything it cannot see into.

use std::collections::HashSet;

use crate::cast::{Compound, ExprKind, Expression, Identifier, Statement, StmtKind};

/// What a statement may write: named variables, the implicit effect token, or
/// anything at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteSet {
    names: HashSet<Identifier>,
    effects: bool,
    everything: bool,
}

impl WriteSet {
    /// Whether `name` may be written. Always true for an unbounded set.
    pub fn writes(&self, name: &Identifier) -> bool {
        self.everything || self.names.contains(name)
    }

    /// Whether the implicit effect token may be written (a call occurs).
    pub fn has_effects(&self) -> bool {
        self.effects || self.everything
    }

    /// Whether the walk met something it cannot see into, so the set stands
    /// for every variable in scope.
    pub fn is_unbounded(&self) -> bool {
        self.everything
    }

    /// The variables written by name. Excludes whatever `is_unbounded` implies.
    pub fn names(&self) -> impl Iterator<Item = &Identifier> {
        self.names.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.effects && !self.everything
    }
}

/// The write-set of every statement in `compound`, nested ones included.
pub fn of_compound(compound: &Compound) -> WriteSet {
    let mut out = WriteSet::default();
    walk_compound(compound, &mut out);
    out
}

/// The write-set of `statement`, nested statements included.
pub fn of_statement(statement: &Statement) -> WriteSet {
    let mut out = WriteSet::default();
    walk_statement(statement, &mut out);
    out
}

fn walk_compound(compound: &Compound, out: &mut WriteSet) {
    for statement in &compound.statements {
        walk_statement(statement, out);
    }
}

fn walk_statement(statement: &Statement, out: &mut WriteSet) {
    match &statement.kind {
        StmtKind::Declaration { name, value } => {
            if let Some(value) = value {
                walk_expression(value, out);
            }
            record_declaration(name, value.is_some(), out);
        }
        StmtKind::Assign { lhs, rhs } | StmtKind::CompoundAssign { lhs, rhs, .. } => {
            record_target(lhs, out);
            walk_expression(rhs, out);
        }
        StmtKind::IncDec { target, .. } => record_target(target, out),
        StmtKind::ExprStmt(expression) => walk_expression(expression, out),
        StmtKind::Return(value) => {
            if let Some(value) = value {
                walk_expression(value, out);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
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
        // Whatever it holds is invisible, so it may write anything.
        StmtKind::Unsupported { .. } => out.everything = true,
    }
}

fn walk_expression(expression: &Expression, out: &mut WriteSet) {
    match &expression.kind {
        ExprKind::Call { args, .. } => {
            out.effects = true;
            for arg in args {
                walk_expression(arg, out);
            }
        }
        ExprKind::BinaryOp { lhs, rhs, .. } => {
            walk_expression(lhs, out);
            walk_expression(rhs, out);
        }
        ExprKind::Unsupported { .. } => out.everything = true,
        ExprKind::Variable(_) | ExprKind::Int(_) | ExprKind::String(_) => {}
    }
}

/// Records the assignment target `target`; one that is not a bare variable
/// (`*p`, `a[i]`) may alias anything, so it makes the set unbounded.
fn record_target(target: &Expression, out: &mut WriteSet) {
    match &target.kind {
        ExprKind::Variable(name) => {
            out.names.insert(name.clone());
        }
        _ => out.everything = true,
    }
}

/// Records what declaring `name` contributes to the write-set.
fn record_declaration(name: &Identifier, has_initializer: bool, out: &mut WriteSet) {
    if has_initializer {
        out.names.insert(name.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower::build_translation_unit;

    fn id(name: &str) -> Identifier {
        Identifier(name.to_string())
    }

    /// The write-set of statement `index` in the body of the first function.
    fn statement_set(src: &str, index: usize) -> WriteSet {
        let unit = build_translation_unit(src);
        let function = unit.functions().next().expect("a function");
        of_statement(&function.body.statements[index])
    }

    fn named(set: &WriteSet) -> HashSet<Identifier> {
        set.names().cloned().collect()
    }

    fn names_of(names: &[&str]) -> HashSet<Identifier> {
        names.iter().map(|n| id(n)).collect()
    }

    #[test]
    fn both_branches_of_an_if_contribute() {
        let set = statement_set(
            "int f(int x, int y, int c) { if (c) { x = 5; } else { y = 9; } return x; }",
            0,
        );
        assert_eq!(named(&set), names_of(&["x", "y"]));
        assert!(!set.has_effects() && !set.is_unbounded());
    }

    #[test]
    fn nested_compounds_are_walked() {
        let set = statement_set(
            "int f(int a, int n) { while (n) { if (n) { a = 1; } n = n - 1; } return a; }",
            0,
        );
        assert_eq!(named(&set), names_of(&["a", "n"]));
    }

    #[test]
    fn compound_assignment_and_incdec_are_writes() {
        let set = statement_set(
            "int f(int s, int n) { while (n) { s += n; n--; } return s; }",
            0,
        );
        assert_eq!(named(&set), names_of(&["s", "n"]));
    }

    #[test]
    fn a_do_while_body_is_walked() {
        let set = statement_set("int f(int n) { do { n--; } while (n); return n; }", 0);
        assert_eq!(named(&set), names_of(&["n"]));
    }

    #[test]
    fn a_for_header_contributes_as_well_as_its_body() {
        let set = statement_set(
            "int f(int i, int s, int n) { for (i = 0; i < n; i++) { s = s + i; } return s; }",
            0,
        );
        assert_eq!(named(&set), names_of(&["i", "s"]));
    }

    #[test]
    fn reads_are_not_writes() {
        let set = statement_set("int f(int x, int y) { y = x + 1; return y; }", 0);
        assert_eq!(named(&set), names_of(&["y"]));
    }

    #[test]
    fn a_compound_with_no_assignment_writes_nothing() {
        let set = statement_set("int f(int x, int c) { if (c) { return x; } return 0; }", 0);
        assert!(set.is_empty());
    }

    #[test]
    fn a_call_writes_world_but_no_named_variable() {
        let set = statement_set("int f(int x, int c) { if (c) { g(x); } return x; }", 0);
        assert!(set.has_effects());
        assert!(named(&set).is_empty() && !set.is_unbounded());
    }

    #[test]
    fn a_call_in_a_condition_counts() {
        let set = statement_set("int f(int x) { while (g(x)) { x = 1; } return x; }", 0);
        assert!(set.has_effects());
        assert_eq!(named(&set), names_of(&["x"]));
    }

    #[test]
    fn a_nested_call_in_an_argument_counts() {
        let set = statement_set("int f(int x) { x = h(g(x)); return x; }", 0);
        assert!(set.has_effects());
    }

    #[test]
    fn an_unsupported_statement_may_write_anything() {
        let set = statement_set("int f(int c) { if (c) { goto end; } return 0; }", 0);
        assert!(set.is_unbounded());
        assert!(set.writes(&id("any_name_at_all")));
        assert!(set.has_effects());
    }

    #[test]
    fn an_unsupported_expression_may_write_anything() {
        let set = statement_set("int f(int c) { if (c) { c = c++ + 1; } return c; }", 0);
        assert!(set.is_unbounded());
    }

    #[test]
    fn a_store_through_a_pointer_may_write_anything() {
        let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
        assert!(set.is_unbounded());
    }

    #[test]
    fn an_initialized_declaration_writes_its_name() {
        let set = statement_set("int f(int c) { if (c) { int t = 1; } return c; }", 0);
        assert_eq!(named(&set), names_of(&["t"]));
    }

    #[test]
    fn an_uninitialized_declaration_writes_nothing() {
        let set = statement_set("int f(int c) { if (c) { int t; } return c; }", 0);
        assert!(set.is_empty());
    }

    #[test]
    fn a_call_in_an_initializer_counts() {
        let set = statement_set("int f(int c) { int t = g(c); return t; }", 0);
        assert!(set.has_effects());
        assert_eq!(named(&set), names_of(&["t"]));
    }

    #[test]
    fn a_shadowing_declaration_is_recorded_under_the_shared_name() {
        let set = statement_set(
            "int f(int x) { do { int x = g(); h(x); } while (x); return 0; }",
            0,
        );
        assert_eq!(named(&set), names_of(&["x"]));
        assert!(set.has_effects());
    }
}
