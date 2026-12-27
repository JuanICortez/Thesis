//! Constant folding: CAst → CAst, run after the source rewrite and translation.
//!
//! Replaces an arithmetic, comparison, logical or unary `-` / `!` expression over integer literals
//! with the literal it evaluates to. Comparisons and logical operators yield `0` or
//! `1`, as in C. Anything undefined or out of `i64` range is left as written.
use crate::cast::walk::for_each_statement_mut;
use crate::cast::{BinOp, ExprKind, Expression, ItemKind, Statement, StmtKind, TranslationUnit};

/// Folds every constant expression over integer literals in `unit` into an `Int`.
pub fn fold_constants(mut unit: TranslationUnit) -> TranslationUnit {
    for item in &mut unit.items {
        if let ItemKind::Function(function) = &mut item.kind {
            for_each_statement_mut(&mut function.body, &mut fold_statement);
        }
    }
    unit
}

/// `x << n` when `n` is in `0..64` and no set bit is shifted out.
fn shift_left(x: i64, n: i64) -> Option<i64> {
    let n = u32::try_from(n).ok()?;
    let shifted = x.checked_shl(n)?;
    (shifted >> n == x).then_some(shifted)
}

/// `x >> n` (arithmetic) when `n` is in `0..64`.
fn shift_right(x: i64, n: i64) -> Option<i64> {
    x.checked_shr(u32::try_from(n).ok()?)
}

/// The value of `x op y` (`0` or `1` for comparisons and logic), or `None` when it is undefined.
fn evaluate(op: &BinOp, x: i64, y: i64) -> Option<i64> {
    match op {
        BinOp::Add => x.checked_add(y),
        BinOp::Sub => x.checked_sub(y),
        BinOp::Mul => x.checked_mul(y),
        // `checked_div` also covers `i64::MIN / -1`, which overflows.
        BinOp::Div => x.checked_div(y),
        BinOp::Mod => x.checked_rem(y),
        BinOp::Shl => shift_left(x, y),
        BinOp::Shr => shift_right(x, y),

        BinOp::Le => Some((x <= y) as i64),
        BinOp::Ge => Some((x >= y) as i64),
        BinOp::Lt => Some((x < y) as i64),
        BinOp::Gt => Some((x > y) as i64),
        BinOp::Eq => Some((x == y) as i64),
        BinOp::Ne => Some((x != y) as i64),

        BinOp::And => Some((x != 0 && y != 0) as i64),
        BinOp::Or => Some((x != 0 || y != 0) as i64),
    }
}

/// Folds the expressions a statement holds directly; nested bodies are the walker's job.
fn fold_statement(statement: &mut Statement) {
    match &mut statement.kind {
        StmtKind::Declaration { value, .. } => value.iter_mut().for_each(fold_expression),
        StmtKind::Assign { lhs, rhs } | StmtKind::CompoundAssign { lhs, rhs, .. } => {
            fold_expression(lhs);
            fold_expression(rhs);
        }
        StmtKind::IncDec { target, .. } => fold_expression(target),
        StmtKind::ExprStmt(expression) => fold_expression(expression),
        StmtKind::Return(value) => value.iter_mut().for_each(fold_expression),
        StmtKind::If { condition, .. }
        | StmtKind::While { condition, .. }
        | StmtKind::DoWhile { condition, .. } => fold_expression(condition),
        StmtKind::For { condition, .. } => condition.iter_mut().for_each(fold_expression),
        StmtKind::Break | StmtKind::Continue | StmtKind::Unsupported { .. } => {}
    }
}

/// Folds `expression` bottom-up; a folded node keeps the span of the whole original expression.
fn fold_expression(expression: &mut Expression) {
    match &mut expression.kind {
        ExprKind::BinaryOp { op, lhs, rhs } => {
            fold_expression(lhs);
            fold_expression(rhs);
            if let (ExprKind::Int(x), ExprKind::Int(y)) = (&lhs.kind, &rhs.kind) {
                if let Some(value) = evaluate(op, *x, *y) {
                    expression.kind = ExprKind::Int(value);
                }
            }
        }
        ExprKind::Call { args, .. } => args.iter_mut().for_each(fold_expression),
        ExprKind::Neg(inner) => {
            fold_expression(inner);
            if let ExprKind::Int(x) = inner.kind {
                if let Some(value) = x.checked_neg() {
                    expression.kind = ExprKind::Int(value);
                }
            }
        }
        ExprKind::Not(inner) => {
            fold_expression(inner);
            if let ExprKind::Int(x) = inner.kind {
                expression.kind = ExprKind::Int((x == 0) as i64);
            }
        }
        ExprKind::Ternary { condition, if_true, if_false } => {
            fold_expression(condition);
            fold_expression(if_true);
            fold_expression(if_false);
        }
        ExprKind::AddrOf(inner) | ExprKind::Deref(inner) => fold_expression(inner),
        ExprKind::Variable(_)
        | ExprKind::Int(_)
        | ExprKind::String(_)
        | ExprKind::Unsupported { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::{dump, ExprKind, StmtKind};
    use crate::span::Span;
    use crate::testing::{lower, unsupported_counts, CORPUS};

    fn function(body: &str) -> String {
        format!("int f(int a, int n) {{ {body} }}")
    }

    fn folded(body: &str) -> String {
        dump(&fold_constants(lower(&function(body))))
    }

    /// Both bodies dump identically once folded.
    fn same(left: &str, right: &str) {
        assert_eq!(folded(left), folded(right), "{left}  vs  {right}");
    }

    fn declines(body: &str) {
        assert_eq!(folded(body), dump(&lower(&function(body))), "{body}");
    }

    #[test]
    fn folds_each_supported_operator() {
        same("return 1 + 2;", "return 3;");
        same("return 5 - 2;", "return 3;");
        same("return 3 * 4;", "return 12;");
        same("return 7 / 2;", "return 3;");
        same("return 7 % 3;", "return 1;");
        same("return 1 << 3;", "return 8;");
        same("return 16 >> 2;", "return 4;");
        assert_ne!(
            folded("return 1 + 2;"),
            dump(&lower(&function("return 1 + 2;")))
        );
    }

    #[test]
    fn folds_comparisons_and_logic_to_zero_or_one() {
        same("return 1 < 2;", "return 1;");
        same("return 2 <= 1;", "return 0;");
        same("return 3 == 3;", "return 1;");
        same("return 1 && 0;", "return 0;");
        same("return 0 || 5;", "return 1;");
        same("return (0 - 1) < 1;", "return 1;"); // negatives compare as signed
    }

    #[test]
    fn folds_negation_and_logical_not_of_a_literal() {
        same("return - 5;", "return -5;");
        same("return -(2 + 3);", "return -5;");
        same("return -(-3);", "return 3;");
        same("return !0;", "return 1;");
        same("return !5;", "return 0;");
        same("return !(1 < 2);", "return 0;");
        same("return !!7;", "return 1;");
    }

    #[test]
    fn leaves_negation_and_not_of_a_variable_alone() {
        declines("return -a;");
        declines("return !a;");
        let dumped = folded("return -(a + 1 + 1);");
        assert!(dumped.contains("Neg"), "{dumped}");
    }

    #[test]
    fn declines_to_negate_the_smallest_integer() {
        let dumped = folded("return -(-9223372036854775808);");
        assert!(dumped.contains("Neg"), "{dumped}");
    }

    #[test]
    fn folds_inside_a_ternary_but_keeps_the_ternary() {
        same("return a ? 1 + 2 : 4 - 1;", "return a ? 3 : 3;");
        same("return (1 + 1) ? a : n;", "return 2 ? a : n;");
        let dumped = folded("return 1 ? a : n;");
        assert!(dumped.contains("Ternary"), "{dumped}");
    }

    #[test]
    fn leaves_short_circuit_with_a_non_literal_operand_alone() {
        declines("return 0 && g();");
    }

    #[test]
    fn remainder_and_shift_follow_c_truncation_through_negatives() {
        same("return (0 - 7) % 3;", "return 0 - 1;");
        same("return (0 - 8) >> 1;", "return 0 - 4;");
    }

    #[test]
    fn declines_when_the_result_is_undefined() {
        for expression in [
            "1 / 0",
            "1 % 0",
            "1 << 64",
            "1 >> 64",
            "4611686018427387904 << 2",
            "9223372036854775807 + 1",
        ] {
            declines(&format!("return {expression};"));
        }
    }

    #[test]
    fn a_negative_shift_amount_folds_its_operand_but_not_the_shift() {
        let dumped = folded("return 1 << (0 - 1);");
        assert!(dumped.contains("BinaryOp Shl"), "{dumped}");
        assert!(dumped.contains("Int -1"), "{dumped}");
    }

    #[test]
    fn folds_inside_non_constant_expressions() {
        same("return a + (1 + 2);", "return a + 3;");
        same("g(1 + 2);", "g(3);");
        same("while (n < 2 * 5) { n = n; }", "while (n < 10) { n = n; }");
        same("if (1 + 1) { g(); }", "if (2) { g(); }");
    }

    #[test]
    fn the_folded_node_spans_the_whole_expression() {
        let src = "int f(void) { return 1 + 2; }";
        let unit = fold_constants(lower(src));
        let body = &unit.functions().next().expect("one function").body;
        let StmtKind::Return(Some(expression)) = &body.statements[0].kind else {
            panic!("expected a return with a value");
        };
        let start = src.find("1 + 2").unwrap();
        assert!(
            matches!(expression.kind, ExprKind::Int(3)),
            "{expression:?}"
        );
        assert_eq!(expression.span, Span::new(start, start + "1 + 2".len()));
    }

    #[test]
    fn fold_is_idempotent() {
        for src in CORPUS {
            let once = fold_constants(lower(src));
            let twice = fold_constants(once.clone());
            assert_eq!(dump(&once), dump(&twice), "not idempotent on:\n{src}");
        }
    }

    #[test]
    fn fold_never_introduces_unsupported() {
        for src in CORPUS {
            let before = lower(src);
            let before_counts = unsupported_counts(&before);
            for (kind, after) in unsupported_counts(&fold_constants(before)) {
                let before = before_counts.get(&kind).copied().unwrap_or(0);
                assert!(after <= before, "extra `{kind}` node(s) on:\n{src}");
            }
        }
    }

    #[test]
    fn fold_is_not_vacuous() {
        let changed = CORPUS.iter().any(|src| {
            let unit = lower(src);
            dump(&unit) != dump(&fold_constants(unit.clone()))
        });
        assert!(changed, "no CORPUS entry changes under fold_constants");
    }
}
