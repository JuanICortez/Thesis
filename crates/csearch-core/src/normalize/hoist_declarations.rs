//! Moves every local declaration to the top of the function body.

use std::collections::HashSet;

use crate::cast::{
    Compound, ExprKind, Expression, Function, Identifier, ItemKind, Statement, StmtKind,
    TranslationUnit,
};
use crate::span::Span;

/// Lifts each `StmtKind::Declaration` to the start of the enclosing function,
/// leaving an assignment behind where the declaration used to be.
///
/// The point is to make the set of a function's locals statically known at one
/// place, which is what lets stage 3 bind a slot per variable up front instead
/// of discovering names mid-traversal. It also removes the last reason a block
/// has to exist, so [`flatten_blocks`](super::flatten_blocks) runs after this
/// one and finds nothing left to guard against.
///
/// **Soundness: the initializer does not move.** `int x = f();` becomes
/// `int x;` at the top plus `x = f();` in place. Hoisting the initializer with
/// the declaration would run `f()` earlier — before the statements that used to
/// precede it, possibly before the values it reads exist. Only the *declaration*
/// is a compile-time act; the initialization is a statement like any other and
/// stays where it was written. This is the whole reason the pass is sound at
/// all, and it is why the CAst keeps `Declaration { value: Option<_> }` rather
/// than a separate `DeclareUninit`.
///
/// **Collisions are accepted.** Two sibling blocks may each declare `x`, and an
/// inner block may shadow an outer `x`; hoisting both merges them into one
/// declaration. Stage 3 binds names, so the merged form is searched the same
/// way, and no renaming is attempted (see "meaning over soundness" in the plan).
///
/// **Soundness trap: uninitialized declarations inside loops.** A
/// declaration with an initializer is fine to hoist even out of a loop body —
/// the assignment left behind re-runs each iteration, which is exactly what C
/// does when it creates a fresh object per iteration. `int x;` with no
/// initializer is not: per-iteration C gives an indeterminate value each time,
/// while the hoisted form lets the previous iteration's value leak into the
/// next. Reading it is undefined behaviour either way, so no *conforming*
/// program can tell the difference — but a search index built on this IR would
/// claim two programs equal that a reader would not. The pass declines: an
/// uninitialized declaration inside a loop body, at any depth, stays where it
/// is (`keeps_in_place`). Accepting the difference instead is a one-line change.
///
/// **Not in scope, because the CAst cannot express it:** variable-length
/// arrays (the size expression genuinely cannot be evaluated at block entry),
/// `static` locals (one object for the whole program, not one per activation),
/// and `goto` jumping over a declaration.
///
/// **Idempotence** falls out: a hoisted body has all its declarations already
/// at the top, and what is left at the original sites are `Assign`s, not
/// `Declaration`s, so a second run finds nothing to move. The pass must
/// preserve the relative order of the declarations it hoists, or it will fail
/// the property on any body with two of them.
///
/// A local that redeclares a parameter's name is not declared again at the top:
/// the parameter is already that name's binding, and only the initializer stays
/// behind as an assignment.
pub(super) fn hoist_declarations(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            hoist_in_function(function);
        }
    }
    unit
}

/// The names lifted so far, in the order their first declaration was met.
struct Hoisted {
    declared: HashSet<Identifier>,
    order: Vec<(Identifier, Span)>,
}

impl Hoisted {
    fn declare(&mut self, name: &Identifier, span: Span) {
        if self.declared.insert(name.clone()) {
            self.order.push((name.clone(), span));
        }
    }
}

fn hoist_in_function(function: &mut Function) {
    let mut hoisted = Hoisted {
        declared: function.params.iter().cloned().collect(),
        order: Vec::new(),
    };
    lift(&mut function.body, false, &mut hoisted);

    let declarations = hoisted.order.into_iter().map(|(name, span)| {
        Statement::new(StmtKind::Declaration { name, value: None }, span)
    });
    function.body.statements.splice(0..0, declarations);
}

/// Replaces each declaration in `compound`, at any depth, by its initializer as
/// an assignment (or by nothing), recording the name in `hoisted`.
fn lift(compound: &mut Compound, in_loop: bool, hoisted: &mut Hoisted) {
    let statements = std::mem::take(&mut compound.statements);
    for mut statement in statements {
        let span = statement.span;
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                lift(then_branch, in_loop, hoisted);
                if let Some(else_branch) = else_branch {
                    lift(else_branch, in_loop, hoisted);
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => lift(body, true, hoisted),
            StmtKind::Declaration { name, value } if !keeps_in_place(in_loop, value.is_some()) => {
                hoisted.declare(name, span);
                if let Some(rhs) = value.take() {
                    let lhs = Expression::new(ExprKind::Variable(name.clone()), span);
                    let assign = Statement::new(StmtKind::Assign { lhs, rhs }, span);
                    compound.statements.push(assign);
                }
                continue;
            }
            _ => {}
        }
        compound.statements.push(statement);
    }
}

/// Whether a declaration stays where it was written instead of being hoisted.
fn keeps_in_place(in_loop: bool, has_initializer: bool) -> bool {
    in_loop && !has_initializer
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;
    use crate::cast::{dump, print};

    fn rewritten(src: &str) -> String {
        print(&hoist_declarations(lower(src))).expect("the sources here are fully modelled")
    }

    #[test]
    fn an_initialized_declaration_is_split_and_the_initializer_stays() {
        assert_eq!(
            rewritten("int f(void) { g(); int a = h(); return a; }"),
            "int f(void) {\n    int a;\n    g();\n    a = h();\n    return a;\n}\n",
        );
    }

    #[test]
    fn an_uninitialized_declaration_only_moves() {
        assert_eq!(
            rewritten("int f(void) { g(); int a; a = h(); return a; }"),
            "int f(void) {\n    int a;\n    g();\n    a = h();\n    return a;\n}\n",
        );
    }

    #[test]
    fn declarations_keep_their_relative_order() {
        let out = rewritten("int f(void) { g(); int a; h(); int b = 1; return a; }");
        assert!(out.starts_with("int f(void) {\n    int a;\n    int b;\n    g();"), "{out}");
    }

    #[test]
    fn a_declaration_in_a_branch_is_lifted_out() {
        assert_eq!(
            rewritten("int f(int n) { if (n) { int a = g(n); return a; } else { return 0; } }"),
            "int f(int n) {\n    int a;\n    if (n) {\n        a = g(n);\n        return a;\n    } else {\n        return 0;\n    }\n}\n",
        );
    }

    #[test]
    fn an_initialized_declaration_in_a_loop_is_lifted_and_keeps_running_each_iteration() {
        let out = rewritten("int f(int n) { while (n) { int a = g(n); n = n - a; } return n; }");
        assert!(out.starts_with("int f(int n) {\n    int a;\n    while (n) {\n        a = g(n);"), "{out}");
    }

    #[test]
    fn sibling_declarations_of_one_name_merge_into_one() {
        let out = rewritten(
            "int f(int n) { if (n) { int a = 1; g(a); } else { int a = 2; g(a); } return 0; }",
        );
        assert_eq!(out.matches("int a;").count(), 1, "{out}");
        assert!(out.contains("a = 1;") && out.contains("a = 2;"), "{out}");
    }

    #[test]
    fn a_local_named_like_a_parameter_is_not_declared_again() {
        let out = rewritten("int f(int x) { if (x) { int x = 1; g(x); } return x; }");
        assert_eq!(out.matches("int x").count(), 1, "{out}");
        assert!(out.contains("x = 1;"), "{out}");
    }

    #[test]
    fn a_body_without_declarations_is_unchanged() {
        let src = "int f(int n) { while (n) { n = n - 1; } return n; }";
        assert_eq!(dump(&hoist_declarations(lower(src))), dump(&lower(src)));
    }

    #[test]
    fn the_assignment_and_the_declaration_span_the_original_declaration() {
        let src = "int f(void) { g(); int a = h(); return a; }";
        let unit = hoist_declarations(lower(src));
        let body = &unit.functions().next().expect("one function").body;
        let text = |statement: &Statement| src[statement.span.start..statement.span.end].to_string();
        assert_eq!(text(&body.statements[0]), "int a = h();");
        assert_eq!(text(&body.statements[2]), "int a = h();");
    }

    #[test]
    fn an_uninitialized_declaration_in_a_loop_stays_in_the_loop() {
        let out = rewritten("int f(int n) { while (n) { int a; a = g(n); n = n - a; } return n; }");
        assert!(out.starts_with("int f(int n) {\n    while (n) {\n        int a;"), "{out}");
    }

    #[test]
    fn an_uninitialized_declaration_in_a_branch_of_a_loop_stays_too() {
        let out = rewritten("int f(int n) { while (n) { if (n) { int a; a = 1; g(a); } n = 0; } return n; }");
        assert_eq!(out.matches("int a;").count(), 1, "{out}");
        assert!(out.starts_with("int f(int n) {\n    while (n) {"), "{out}");
    }

    #[test]
    fn a_loop_declaration_kept_in_place_does_not_stop_a_hoist_of_the_same_name() {
        let out = rewritten("int f(int n) { int a = 1; while (n) { int a; a = g(n); n = 0; } return a; }");
        assert!(out.starts_with("int f(int n) {\n    int a;\n    a = 1;"), "{out}");
        assert_eq!(out.matches("int a;").count(), 2, "{out}");
    }
}
