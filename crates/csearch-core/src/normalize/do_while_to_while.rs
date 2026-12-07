//! `do { body } while (cond);` → `while (cond) { body }`.

use crate::cast::{Compound, ItemKind, StmtKind, TranslationUnit};

/// Rewrites `do`-`while` loops into `while` loops so stage 3 sees one loop form.
///
/// The body and the condition are kept as they are; only the guarantee that the
/// body runs once before the first test is dropped. Stage 3 does not model
/// iteration, so that is the one distinction lost, and a query written as a
/// `do`-`while` normalizes the same way. `continue` and `break` keep their
/// targets, which is why no exit test or flag is needed. See "meaning over
/// soundness" in the plan, which records this as an experiment.
pub(super) fn do_while_to_while(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            rewrite_compound(&mut function.body);
        }
    }
    unit
}

fn rewrite_compound(compound: &mut Compound) {
    for statement in &mut compound.statements {
        match &mut statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                rewrite_compound(then_branch);
                if let Some(else_branch) = else_branch {
                    rewrite_compound(else_branch);
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => rewrite_compound(body),
            _ => {}
        }

        if let StmtKind::DoWhile { body, condition } = &statement.kind {
            statement.kind = StmtKind::While {
                condition: condition.clone(),
                body: body.clone(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::lower;
    use super::*;
    use crate::cast::{dump, print};

    fn rewritten(src: &str) -> String {
        print(&do_while_to_while(lower(src))).expect("the corpus here is fully modelled")
    }

    #[test]
    fn a_do_while_becomes_a_while_with_the_same_body() {
        assert_eq!(
            rewritten("int f(int n) { do { n--; } while (n < 5); return n; }"),
            "int f(int n) {\n    \
                 while (n < 5) {\n        \
                     n--;\n    \
                 }\n    \
                 return n;\n\
             }\n",
        );
    }

    /// `continue` and `break` keep their loop, so they are left untouched.
    #[test]
    fn continue_and_break_are_left_alone() {
        let out = rewritten(
            "int f(int n) { do { if (n) { continue; } else { break; } } while (n); return 0; }",
        );
        assert!(!out.contains("do"), "{out}");
        assert_eq!(out.matches("continue;").count(), 1, "{out}");
        assert_eq!(out.matches("break;").count(), 1, "{out}");
    }

    #[test]
    fn nested_and_enclosed_loops_are_rewritten() {
        let out = rewritten(
            "int f(int n) { if (n) { do { do { n--; } while (n); } while (n); } return 0; }",
        );
        assert!(!out.contains("do"), "{out}");
        assert_eq!(out.matches("while (n)").count(), 2, "{out}");
    }

    #[test]
    fn a_condition_with_a_call_is_kept_whole() {
        let out = rewritten("int f(int n) { do { n--; } while (g(n)); return n; }");
        assert!(out.contains("while (g(n))"), "{out}");
    }

    /// Opaque parts are no obstacle: nothing is inspected or copied.
    #[test]
    fn a_loop_with_opaque_parts_is_still_rewritten() {
        let out = dump(&do_while_to_while(lower(
            "int f(int n) { do { switch (n) { case 1: continue; } } while (n ? 1 : 0); return 0; }",
        )));
        assert!(out.contains("While") && !out.contains("DoWhile"), "{out}");
    }

    #[test]
    fn the_while_spans_the_loop_it_came_from() {
        let src = "int f(void) { do { } while (g()); }";
        let unit = do_while_to_while(lower(src));
        let function = unit.functions().next().expect("one function");
        let span = function.body.statements[0].span;
        assert_eq!(&src[span.start..span.end], "do { } while (g());");
    }
}
