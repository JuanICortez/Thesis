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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower::build_translation_unit;

    fn id(name: &str) -> Identifier {
        Identifier(name.to_string())
    }

    /// The write-set of statement `index` in the body of the first function.
    fn statement_set(src: &str, index: usize) -> Summary {
        let unit = build_translation_unit(src);
        let function = unit.functions().next().expect("a function");
        of_statement(&function.body.statements[index])
    }

    fn named(set: &NameSet) -> HashSet<Identifier> {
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
        assert_eq!(named(&set.writes), names_of(&["x", "y"]));
        assert!(!set.effect && !set.writes.is_unbounded());
    }

    #[test]
    fn nested_compounds_are_walked() {
        let set = statement_set(
            "int f(int a, int n) { while (n) { if (n) { a = 1; } n = n - 1; } return a; }",
            0,
        );
        assert_eq!(named(&set.writes), names_of(&["a", "n"]));
    }

    #[test]
    fn compound_assignment_and_incdec_are_writes() {
        let set = statement_set(
            "int f(int s, int n) { while (n) { s += n; n--; } return s; }",
            0,
        );
        assert_eq!(named(&set.writes), names_of(&["s", "n"]));
    }

    #[test]
    fn a_do_while_body_is_walked() {
        let set = statement_set("int f(int n) { do { n--; } while (n); return n; }", 0);
        assert_eq!(named(&set.writes), names_of(&["n"]));
    }

    #[test]
    fn a_for_header_contributes_as_well_as_its_body() {
        let set = statement_set(
            "int f(int i, int s, int n) { for (i = 0; i < n; i++) { s = s + i; } return s; }",
            0,
        );
        assert_eq!(named(&set.writes), names_of(&["i", "s"]));
    }

    #[test]
    fn reads_are_not_writes() {
        let set = statement_set("int f(int x, int y) { y = x + 1; return y; }", 0);
        assert_eq!(named(&set.writes), names_of(&["y"]));
    }

    #[test]
    fn a_compound_with_no_assignment_writes_nothing_but_a_return_is_an_effect() {
        let set = statement_set("int f(int x, int c) { if (c) { return x; } return 0; }", 0);
        assert!(set.writes.is_empty());
        assert!(set.effect);
    }

    #[test]
    fn a_call_writes_world_but_no_named_variable() {
        let set = statement_set("int f(int x, int c) { if (c) { g(x); } return x; }", 0);
        assert!(set.effect);
        assert!(named(&set.writes).is_empty() && !set.writes.is_unbounded());
    }

    #[test]
    fn a_call_in_a_condition_counts() {
        let set = statement_set("int f(int x) { while (g(x)) { x = 1; } return x; }", 0);
        assert!(set.effect);
        assert_eq!(named(&set.writes), names_of(&["x"]));
    }

    #[test]
    fn a_nested_call_in_an_argument_counts() {
        let set = statement_set("int f(int x) { x = h(g(x)); return x; }", 0);
        assert!(set.effect);
    }

    #[test]
    fn an_unsupported_statement_may_write_anything() {
        let set = statement_set("int f(int c) { if (c) { goto end; } return 0; }", 0);
        assert!(set.writes.is_unbounded());
        assert!(set.writes.contains(&id("any_name_at_all")));
        assert!(set.effect);
    }

    #[test]
    fn an_unsupported_expression_may_write_anything() {
        let set = statement_set("int f(int c) { if (c) { c = c++ + 1; } return c; }", 0);
        assert!(set.writes.is_unbounded());
    }

    #[test]
    fn a_store_through_a_pointer_may_write_anything() {
        let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
        assert!(set.writes.is_unbounded());
    }

    #[test]
    fn an_initialized_declaration_writes_its_name() {
        let set = statement_set("int f(int c) { if (c) { int t = 1; } return c; }", 0);
        assert_eq!(named(&set.writes), names_of(&["t"]));
    }

    #[test]
    fn an_uninitialized_declaration_writes_nothing() {
        let set = statement_set("int f(int c) { if (c) { int t; } return c; }", 0);
        assert!(set.writes.is_empty());
    }

    #[test]
    fn a_call_in_an_initializer_counts() {
        let set = statement_set("int f(int c) { int t = g(c); return t; }", 0);
        assert!(set.effect);
        assert_eq!(named(&set.writes), names_of(&["t"]));
    }

    #[test]
    fn a_shadowing_declaration_is_recorded_under_the_shared_name() {
        let set = statement_set(
            "int f(int x) { do { int x = g(); h(x); } while (x); return 0; }",
            0,
        );
        assert_eq!(named(&set.writes), names_of(&["x"]));
        assert!(set.effect);
    }

    #[test]
    fn a_simple_assignment_reads_its_right_side_not_its_target() {
        let set = statement_set("int f(int x, int y) { y = x + 1; return y; }", 0);
        assert_eq!(named(&set.reads), names_of(&["x"]));
        assert_eq!(named(&set.writes), names_of(&["y"]));
    }

    #[test]
    fn a_compound_assignment_and_incdec_read_their_target() {
        let set = statement_set("int f(int s, int n) { s += n; return s; }", 0);
        assert_eq!(named(&set.reads), names_of(&["s", "n"]));
        let set = statement_set("int f(int n) { n--; return n; }", 0);
        assert_eq!(named(&set.reads), names_of(&["n"]));
    }

    #[test]
    fn a_compound_reads_what_it_may_write() {
        let set = statement_set("int f(int c, int x) { if (c) { x = 5; } return x; }", 0);
        assert!(names_of(&["c", "x"]).is_subset(&named(&set.reads)));
    }

    #[test]
    fn a_condition_and_a_for_header_are_read() {
        let set = statement_set(
            "int f(int i, int s, int n) { for (i = 0; i < n; i++) { s = s + i; } return s; }",
            0,
        );
        assert!(names_of(&["i", "n", "s"]).is_subset(&named(&set.reads)));
    }

    #[test]
    fn a_return_is_an_effect() {
        let set = statement_set("int f(int x) { return x; }", 0);
        assert!(set.effect);
        assert_eq!(named(&set.reads), names_of(&["x"]));
    }

    #[test]
    fn a_compound_holding_a_return_is_an_effect() {
        let set = statement_set("int f(int c, int x) { if (c) { return x; } return 0; }", 0);
        assert!(set.effect);
    }

    #[test]
    fn an_unsupported_statement_touches_everything() {
        let set = statement_set("int f(int c) { if (c) { goto end; } return 0; }", 0);
        assert!(set.reads.is_unbounded() && set.writes.is_unbounded());
        assert!(set.effect);
    }

    #[test]
    fn a_pointer_store_reads_and_writes_everything() {
        let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
        assert!(set.reads.is_unbounded() && set.writes.is_unbounded());
    }
}
