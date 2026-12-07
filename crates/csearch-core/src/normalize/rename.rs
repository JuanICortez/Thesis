//! Renaming infrastructure shared by the stage-2 passes that move declarations.
//!
//! Not a pass: nothing here is in [`super::PASSES`]. It exists for the passes
//! that hoist a declaration out of the scope it was written in —
//! `for_to_while` today, `hoist_declarations` and `flatten_blocks` next — and
//! that currently have to decline when the hoisted name is already taken. A
//! rename removes that clash instead of declining on it.
//!
//! **A rename is uniform.** Every occurrence of `from` in the region — binder,
//! use, call target — becomes `to`, so a shadowing declaration inside the
//! region keeps its shadowing structure and the meaning is unchanged. That is
//! only correct when the region is exactly the scope of the binder being
//! renamed, which is the caller's to guarantee, and when `to` is fresh, which
//! [`fresh_name`] is for.
//!
//! **An `Unsupported` node blocks the rename.** It is opaque and may mention
//! `from`, so renaming around it would leave a dangling reference. Every
//! function here returns `None` rather than rewrite a region it cannot read in
//! full, and returns a renamed *copy* instead of editing in place, so a blocked
//! rename leaves the input untouched and the caller has nothing to undo.

use std::collections::HashSet;

use crate::cast::{Compound, ExprKind, Expression, Function, Identifier, Statement, StmtKind};

/// Every name `function` mentions — parameters, declarations, variable uses and
/// call targets, at any depth. The `taken` set [`fresh_name`] wants.
///
/// Only what the CAst models. An `Unsupported` node may mention names this
/// cannot see, so a fresh name is fresh with respect to the modelled tree, not
/// to the source; a caller that needs more should check for `Unsupported`
/// outside the region it renames.
pub(super) fn names_in(function: &Function) -> HashSet<Identifier> {
    let mut names: HashSet<Identifier> = function.params.iter().cloned().collect();
    names_in_compound(&function.body, &mut names);
    names
}

/// `base_1`, `base_2`, … — the first that is not in `taken`. Deterministic, so
/// a pass that renames is still idempotent and its output is reproducible.
pub(super) fn fresh_name(base: &Identifier, taken: &HashSet<Identifier>) -> Identifier {
    (1..)
        .map(|n| Identifier(format!("{}_{n}", base.0)))
        .find(|candidate| !taken.contains(candidate))
        .expect("an unbounded range always yields a free name")
}

/// A copy of `statements` with `from` renamed to `to`, or `None` if any of them
/// is, or contains, an `Unsupported` node.
pub(super) fn rename_statements(
    statements: &[Statement],
    from: &Identifier,
    to: &Identifier,
) -> Option<Vec<Statement>> {
    statements
        .iter()
        .map(|statement| rename_statement(statement, from, to))
        .collect()
}

/// Whether `statements` hold no `Unsupported` node, in a statement or an
/// expression, at any depth.
pub(super) fn is_readable(statements: &[Statement]) -> bool {
    let name = Identifier(String::new());
    rename_statements(statements, &name, &name).is_some()
}

/// [`rename_statements`] for a single expression.
pub(super) fn rename_expression(
    expression: &Expression,
    from: &Identifier,
    to: &Identifier,
) -> Option<Expression> {
    let rename = |inner: &Expression| rename_expression(inner, from, to);
    let swap = |name: &Identifier| {
        if name == from {
            to.clone()
        } else {
            name.clone()
        }
    };

    let kind = match &expression.kind {
        ExprKind::Variable(name) => ExprKind::Variable(swap(name)),
        ExprKind::Int(_) | ExprKind::String(_) => expression.kind.clone(),
        ExprKind::BinaryOp { op, lhs, rhs } => ExprKind::BinaryOp {
            op: op.clone(),
            lhs: Box::new(rename(lhs)?),
            rhs: Box::new(rename(rhs)?),
        },
        ExprKind::Call { callee, args } => ExprKind::Call {
            callee: swap(callee),
            args: args.iter().map(rename).collect::<Option<_>>()?,
        },
        ExprKind::Unsupported { .. } => return None,
    };
    Some(Expression::new(kind, expression.span))
}

pub(super) fn rename_compound(
    compound: &Compound,
    from: &Identifier,
    to: &Identifier,
) -> Option<Compound> {
    Some(Compound {
        statements: rename_statements(&compound.statements, from, to)?,
        span: compound.span,
    })
}

fn rename_statement(
    statement: &Statement,
    from: &Identifier,
    to: &Identifier,
) -> Option<Statement> {
    let expr = |expression: &Expression| rename_expression(expression, from, to);
    let block = |compound: &Compound| rename_compound(compound, from, to);
    let swap = |name: &Identifier| {
        if name == from {
            to.clone()
        } else {
            name.clone()
        }
    };

    let kind = match &statement.kind {
        StmtKind::Declaration { name, value } => StmtKind::Declaration {
            name: swap(name),
            value: value
                .as_ref()
                .map_or(Some(None), |inner| expr(inner).map(Some))?,
        },
        StmtKind::Assign { lhs, rhs } => StmtKind::Assign {
            lhs: expr(lhs)?,
            rhs: expr(rhs)?,
        },
        StmtKind::CompoundAssign { op, lhs, rhs } => StmtKind::CompoundAssign {
            op: *op,
            lhs: expr(lhs)?,
            rhs: expr(rhs)?,
        },
        StmtKind::IncDec { op, target } => StmtKind::IncDec {
            op: *op,
            target: expr(target)?,
        },
        StmtKind::ExprStmt(value) => StmtKind::ExprStmt(expr(value)?),
        StmtKind::Return(value) => StmtKind::Return(
            value
                .as_ref()
                .map_or(Some(None), |inner| expr(inner).map(Some))?,
        ),
        StmtKind::Break => StmtKind::Break,
        StmtKind::Continue => StmtKind::Continue,
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => StmtKind::If {
            condition: expr(condition)?,
            then_branch: block(then_branch)?,
            else_branch: else_branch
                .as_ref()
                .map_or(Some(None), |inner| block(inner).map(Some))?,
        },
        StmtKind::While { condition, body } => StmtKind::While {
            condition: expr(condition)?,
            body: block(body)?,
        },
        StmtKind::DoWhile { body, condition } => StmtKind::DoWhile {
            body: block(body)?,
            condition: expr(condition)?,
        },
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => StmtKind::For {
            init: rename_statements(init, from, to)?,
            condition: condition
                .as_ref()
                .map_or(Some(None), |inner| expr(inner).map(Some))?,
            step: rename_statements(step, from, to)?,
            body: block(body)?,
        },
        StmtKind::Unsupported { .. } => return None,
    };
    Some(Statement::new(kind, statement.span))
}

fn names_in_compound(compound: &Compound, names: &mut HashSet<Identifier>) {
    for statement in &compound.statements {
        names_in_statement(statement, names);
    }
}

fn names_in_statement(statement: &Statement, names: &mut HashSet<Identifier>) {
    match &statement.kind {
        StmtKind::Declaration { name, value } => {
            names.insert(name.clone());
            value
                .iter()
                .for_each(|value| names_in_expression(value, names));
        }
        StmtKind::Assign { lhs, rhs } | StmtKind::CompoundAssign { lhs, rhs, .. } => {
            names_in_expression(lhs, names);
            names_in_expression(rhs, names);
        }
        StmtKind::IncDec { target, .. } | StmtKind::ExprStmt(target) => {
            names_in_expression(target, names)
        }
        StmtKind::Return(value) => value
            .iter()
            .for_each(|value| names_in_expression(value, names)),
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            names_in_expression(condition, names);
            names_in_compound(then_branch, names);
            else_branch
                .iter()
                .for_each(|branch| names_in_compound(branch, names));
        }
        StmtKind::While { condition, body } | StmtKind::DoWhile { body, condition } => {
            names_in_expression(condition, names);
            names_in_compound(body, names);
        }
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => {
            init.iter().for_each(|s| names_in_statement(s, names));
            condition.iter().for_each(|c| names_in_expression(c, names));
            step.iter().for_each(|s| names_in_statement(s, names));
            names_in_compound(body, names);
        }
        StmtKind::Break | StmtKind::Continue | StmtKind::Unsupported { .. } => {}
    }
}

fn names_in_expression(expression: &Expression, names: &mut HashSet<Identifier>) {
    match &expression.kind {
        ExprKind::Variable(name) => {
            names.insert(name.clone());
        }
        ExprKind::BinaryOp { lhs, rhs, .. } => {
            names_in_expression(lhs, names);
            names_in_expression(rhs, names);
        }
        ExprKind::Call { callee, args } => {
            names.insert(callee.clone());
            args.iter().for_each(|arg| names_in_expression(arg, names));
        }
        ExprKind::Int(_) | ExprKind::String(_) | ExprKind::Unsupported { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;
    use crate::cast::{dump, print, TranslationUnit};

    fn id(name: &str) -> Identifier {
        Identifier(name.to_string())
    }

    fn body_of(unit: &TranslationUnit) -> &[Statement] {
        &unit.functions().next().expect("a function").body.statements
    }

    fn renamed(src: &str, from: &str, to: &str) -> Option<String> {
        let unit = lower(src);
        let statements = rename_statements(body_of(&unit), &id(from), &id(to))?;

        let mut out = unit.clone();
        let crate::cast::ItemKind::Function(function) = &mut out.items[0].kind else {
            panic!("a function first");
        };
        function.body.statements = statements;
        Some(print(&out).expect("the corpus here is fully modelled"))
    }

    #[test]
    fn every_occurrence_is_renamed_binder_use_and_call_target() {
        assert_eq!(
            renamed(
                "int f(int n) { int i = 0; i = i + 1; i++; i += n; g(i, i); i(1); return i; }",
                "i",
                "k",
            )
            .expect("fully modelled"),
            "int f(int n) {\n    \
                 int k = 0;\n    \
                 k = k + 1;\n    \
                 k++;\n    \
                 k += n;\n    \
                 g(k, k);\n    \
                 k(1);\n    \
                 return k;\n\
             }\n",
        );
    }

    #[test]
    fn other_names_are_left_alone() {
        let out = renamed("int f(int n) { int j = n; return j + n; }", "i", "k").expect("ok");
        assert_eq!(
            out,
            "int f(int n) {\n    int j = n;\n    return j + n;\n}\n"
        );
    }

    #[test]
    fn it_reaches_into_every_compound_form() {
        let src = "int f(int n) { \
            if (i) { i = 1; } else { i = 2; } \
            while (i) { i--; } \
            do { i++; } while (i); \
            for (i = 0; i < n; i++) { if (i) { break; } else { continue; } } \
            return 0; }";
        let out = renamed(src, "i", "k").expect("ok");
        // The point is that no `i` survives; the printed form is checked
        // elsewhere, so compare identifiers, not layout.
        assert!(
            !out.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|word| word == "i"),
            "{out}"
        );
        assert!(out.contains("for (k = 0; k < n; k++)"), "{out}");
    }

    /// Spans keep pointing at the text the node came from — the old name — so a
    /// rename does not invent source positions.
    #[test]
    fn spans_are_preserved() {
        let unit = lower("int f(void) { int i = 0; return i; }");
        let out = rename_statements(body_of(&unit), &id("i"), &id("k")).expect("ok");
        for (before, after) in body_of(&unit).iter().zip(&out) {
            assert_eq!(before.span, after.span);
        }
    }

    #[test]
    fn an_unsupported_statement_blocks_the_rename() {
        assert!(renamed("int f(void) { int i = 0; goto end; return i; }", "i", "k").is_none());
    }

    #[test]
    fn an_unsupported_expression_blocks_the_rename() {
        assert!(renamed("int f(int *p) { int i = 0; return p->x + i; }", "i", "k").is_none());
    }

    /// A blocked rename must have changed nothing: the input is borrowed, so
    /// this is the type system's promise, pinned so it stays one.
    #[test]
    fn a_blocked_rename_leaves_the_input_untouched() {
        let unit = lower("int f(void) { int i = 0; goto end; return i; }");
        let before = dump(&unit);
        assert!(rename_statements(body_of(&unit), &id("i"), &id("k")).is_none());
        assert_eq!(before, dump(&unit));
    }

    #[test]
    fn names_in_collects_params_declarations_uses_and_callees() {
        let unit = lower(
            "int f(int a, int b) { int c = g(a); for (int i = 0; i < b; i++) { h(c); } return c; }",
        );
        let names = names_in(unit.functions().next().expect("a function"));
        let mut names: Vec<_> = names.into_iter().map(|n| n.0).collect();
        names.sort();
        assert_eq!(names, ["a", "b", "c", "g", "h", "i"]);
    }

    #[test]
    fn fresh_name_skips_what_is_taken_and_is_deterministic() {
        let taken: HashSet<_> = [id("i"), id("i_1"), id("i_2")].into_iter().collect();
        assert_eq!(fresh_name(&id("i"), &taken), id("i_3"));
        assert_eq!(fresh_name(&id("i"), &taken), id("i_3"));
        assert_eq!(fresh_name(&id("j"), &taken), id("j_1"));
    }
}
