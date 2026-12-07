//! Traversals shared by the stage-2 passes that rewrite statements.
//!
//! Both visit children before parents, so a pass sees an inner loop already
//! rewritten by the time it reaches the loop that holds it.
use crate::cast::{Compound, Statement, StmtKind};

/// Calls `f` on every statement in `compound`, at any depth, children first.
/// This includes the statements in a `for`'s `init` and `step`.
pub(super) fn for_each_statement_mut(compound: &mut Compound, f: &mut impl FnMut(&mut Statement)) {
    let statements = std::mem::take(&mut compound.statements);

    for mut statement in statements {
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                for_each_statement_mut(then_branch, f);
                if let Some(else_compound) = else_branch {
                    for_each_statement_mut(else_compound, f);
                }
            }
            StmtKind::While { body, .. } | StmtKind::DoWhile { body, .. } => {
                for_each_statement_mut(body, f)
            }
            StmtKind::For {
                init, step, body, ..
            } => {
                init.iter_mut().for_each(&mut *f);
                step.iter_mut().for_each(&mut *f);
                for_each_statement_mut(body, f);
            }
            _ => {}
        }
        f(&mut statement);
        compound.statements.push(statement);
    }
}

/// Like [`for_each_statement_mut`], but `f` replaces each statement with any
/// number of statements, so a pass can expand one statement into several.
/// A `for`'s `init` and `step` are not searched: they hold no blocks.
pub(super) fn flat_map_statements(
    compound: &mut Compound,
    f: &mut impl FnMut(Statement) -> Vec<Statement>,
) {
    let statements = std::mem::take(&mut compound.statements);
    for mut statement in statements {
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                flat_map_statements(then_branch, f);
                if let Some(else_branch) = else_branch {
                    flat_map_statements(else_branch, f);
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => flat_map_statements(body, f),
            _ => {}
        }
        compound.statements.extend(f(statement));
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;

    fn tag(statement: &Statement) -> String {
        let debug = format!("{:?}", statement.kind);
        debug
            .split(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn body_of(src: &str) -> Compound {
        lower(src)
            .functions()
            .next()
            .expect("one function")
            .body
            .clone()
    }

    const SRC: &str = "int f(int n) { \
        while (n) { if (n) { g(1); } else { h(2); } } \
        for (n = 0; n; n++) { k(3); } \
        return 0; }";

    #[test]
    fn for_each_reaches_every_depth_children_first() {
        let mut body = body_of(SRC);
        let mut seen = Vec::new();
        for_each_statement_mut(&mut body, &mut |s| seen.push(tag(s)));

        let at = |name: &str| seen.iter().position(|t| t == name).expect(name);
        assert_eq!(
            seen.iter().filter(|t| *t == "ExprStmt").count(),
            3,
            "{seen:?}"
        );
        assert!(
            at("ExprStmt") < at("If") && at("If") < at("While"),
            "{seen:?}"
        );
        assert!(at("While") < at("Return"), "{seen:?}");
        assert!(seen.contains(&"Assign".to_string()), "init: {seen:?}");
        assert!(seen.contains(&"IncDec".to_string()), "step: {seen:?}");
        assert!(
            at("IncDec") < at("For") && at("Assign") < at("For"),
            "{seen:?}"
        );
        assert_eq!(seen.last().map(String::as_str), Some("Return"), "{seen:?}");
    }

    #[test]
    fn for_each_can_rewrite_in_place() {
        let mut body = body_of(SRC);
        for_each_statement_mut(&mut body, &mut |s| {
            if matches!(s.kind, StmtKind::Return(_)) {
                s.kind = StmtKind::Break;
            }
        });
        assert_eq!(tag(body.statements.last().expect("statements")), "Break");
    }

    #[test]
    fn flat_map_expands_a_statement_and_visits_children_first() {
        let mut body = body_of(SRC);
        let mut seen = Vec::new();
        flat_map_statements(&mut body, &mut |s| {
            seen.push(tag(&s));
            if matches!(s.kind, StmtKind::Return(_)) {
                vec![s.clone(), s]
            } else {
                vec![s]
            }
        });
        let at = |name: &str| seen.iter().position(|t| t == name).expect(name);
        assert!(
            at("ExprStmt") < at("If") && at("If") < at("While"),
            "{seen:?}"
        );
        assert_eq!(body.statements.len(), 4, "while, for, return twice");
    }
}
