//! CAst → C source.
//!
//! Exists for three reasons: golden tests that read as C instead of as `Debug`
//! output, the round-trip property `lower(parse(print(ast))) ≡ ast`, and
//! normalized C that can go straight into the dissertation as a figure.
//!
//! The CAst does not model types, so every declaration prints as `int`. That
//! is lossless in both directions today — nothing downstream reads a type —
//! but it is the first thing to revisit when types are added.

use std::fmt::Write as _;

use super::{
    collect_unsupported, BinOp, Compound, ExprKind, Expression, Function, Identifier, IncDecOp,
    Statement, StmtKind, TranslationUnit, Unsupported,
};

const INDENT: &str = "    ";

/// Precedence of a printed expression, used to decide where parentheses are
/// needed. Higher binds tighter; `PRIMARY` never needs them.
///
/// Only the relative order matters — these are compared against each other and
/// never against a fixed number — but the order has to mirror C's, or the
/// printer emits text that re-parses into a different tree. Comparisons bind
/// looser than arithmetic, which is why adding them renumbered the rest.
const PREC_NEGATIVE_LITERAL: u8 = 0;
const PREC_TERNARY: u8 = 1;
const PREC_LOGICAL_OR: u8 = 2;
const PREC_LOGICAL_AND: u8 = 3;
const PREC_EQUALITY: u8 = 5;
const PREC_RELATIONAL: u8 = 6;
const PREC_SHIFT: u8 = 7;
const PREC_ADDITIVE: u8 = 8;
const PREC_MULTIPLICATIVE: u8 = 9;
const PREC_UNARY: u8 = 10;
const PRIMARY: u8 = 11;

/// Prints `unit` as compilable C.
///
/// Fails if the tree still contains `Unsupported` nodes. There is no C text
/// that means "a construct stage 1 could not model", and inventing one — `0`,
/// an empty statement — would produce exactly the confidently-wrong output
/// this pipeline exists to avoid. Callers that only want to eyeball a tree
/// should use `Debug`; callers that want C should fix the gap the `Err`
/// reports.
pub fn print(unit: &TranslationUnit) -> Result<String, Vec<Unsupported>> {
    let unsupported = collect_unsupported(unit);
    if !unsupported.is_empty() {
        return Err(unsupported);
    }

    let mut out = String::new();
    for (index, function) in unit.functions().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        write_function(&mut out, function);
    }
    Ok(out)
}

fn write_function(out: &mut String, function: &Function) {
    let params = if function.params.is_empty() {
        "void".to_string()
    } else {
        function
            .params
            .iter()
            .map(|Identifier(name)| format!("int {name}"))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let _ = writeln!(out, "int {}({}) {{", function.name.0, params);
    write_compound(out, &function.body, 1);
    out.push_str("}\n");
}

fn write_compound(out: &mut String, compound: &Compound, depth: usize) {
    for statement in &compound.statements {
        write_statement(out, statement, depth);
    }
}

fn write_statement(out: &mut String, statement: &Statement, depth: usize) {
    indent(out, depth);

    match &statement.kind {
        StmtKind::Declaration { .. }
        | StmtKind::Assign { .. }
        | StmtKind::CompoundAssign { .. }
        | StmtKind::IncDec { .. }
        | StmtKind::ExprStmt(_) => {
            let _ = writeln!(out, "{};", simple_statement(&statement.kind));
        }
        StmtKind::Return(Some(value)) => {
            let _ = writeln!(out, "return {};", print_expression(value));
        }
        StmtKind::Return(None) => {
            let _ = writeln!(out, "return;");
        }
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => write_if(out, condition, then_branch, else_branch.as_ref(), depth),
        StmtKind::While { condition, body } => {
            let _ = writeln!(out, "while ({}) {{", print_expression(condition));
            write_compound(out, body, depth + 1);
            indent(out, depth);
            out.push_str("}\n");
        }
        StmtKind::Break => out.push_str("break;\n"),
        StmtKind::Continue => out.push_str("continue;\n"),
        StmtKind::DoWhile { body, condition } => {
            out.push_str("do {\n");
            write_compound(out, body, depth + 1);
            indent(out, depth);
            let _ = writeln!(out, "}} while ({});", print_expression(condition));
        }
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => {
            let _ = writeln!(
                out,
                "for ({}) {{",
                for_header(init, condition.as_ref(), step)
            );
            write_compound(out, body, depth + 1);
            indent(out, depth);
            out.push_str("}\n");
        }
        StmtKind::Unsupported { kind } => {
            let _ = writeln!(out, "/* unsupported: {kind} */");
        }
    }
}

/// A statement as it reads without its trailing `;`, which is also how it reads
/// inside a `for` header.
///
/// Panics on the compound kinds: stage 1 only puts simple statements in a
/// `for` clause, and the callers here match on the kind first.
fn simple_statement(kind: &StmtKind) -> String {
    match kind {
        StmtKind::Declaration { name, value } => match value {
            Some(value) => format!("int {} = {}", name.0, print_expression(value)),
            None => format!("int {}", name.0),
        },
        StmtKind::Assign { lhs, rhs } => {
            format!("{} = {}", print_expression(lhs), print_expression(rhs))
        }
        // For all four modelled operators the compound form is the binary
        // symbol with `=` appended, so there is no second table to keep in
        // step with `op_symbol`.
        StmtKind::CompoundAssign { op, lhs, rhs } => format!(
            "{} {}= {}",
            print_expression(lhs),
            op_symbol(&op.to_binop()),
            print_expression(rhs)
        ),
        StmtKind::IncDec { op, target } => {
            let symbol = match op {
                IncDecOp::Inc => "++",
                IncDecOp::Dec => "--",
            };
            format!("{}{symbol}", print_expression(target))
        }
        StmtKind::ExprStmt(value) => print_expression(value),
        other => unreachable!("not a simple statement: {other:?}"),
    }
}

/// `init; condition; step`, with an absent part left empty.
fn for_header(init: &[Statement], condition: Option<&Expression>, step: &[Statement]) -> String {
    let mut header = format!("{};", clause_list(init));
    if let Some(condition) = condition {
        let _ = write!(header, " {}", print_expression(condition));
    }
    header.push(';');
    if !step.is_empty() {
        let _ = write!(header, " {}", clause_list(step));
    }
    header
}

/// Comma-joined clause statements. Declarations share one `int`, since
/// `int i = 0, int j = 0` is not C.
fn clause_list(statements: &[Statement]) -> String {
    let texts: Vec<String> = statements
        .iter()
        .map(|statement| simple_statement(&statement.kind))
        .collect();
    let all_declarations = !statements.is_empty()
        && statements
            .iter()
            .all(|statement| matches!(statement.kind, StmtKind::Declaration { .. }));
    if all_declarations {
        let declarators: Vec<&str> = texts.iter().map(|text| &text["int ".len()..]).collect();
        format!("int {}", declarators.join(", "))
    } else {
        texts.join(", ")
    }
}

/// Braces go on every branch, even one the source wrote without them — the CAst
/// does not record which form was written, and braces are the form that is
/// always correct.
///
/// An `else if` therefore prints as `} else {` with a nested `if` indented
/// inside it, rather than on one line. That is uglier than the source but it
/// re-parses to the same tree, so the round-trip property holds; the CAst has
/// no `else if` to distinguish it from a genuine nested block anyway. Assumes
/// the caller has already written this statement's indent.
fn write_if(
    out: &mut String,
    condition: &Expression,
    then_branch: &Compound,
    else_branch: Option<&Compound>,
    depth: usize,
) {
    let _ = writeln!(out, "if ({}) {{", print_expression(condition));
    write_compound(out, then_branch, depth + 1);
    indent(out, depth);

    match else_branch {
        Some(else_branch) => {
            out.push_str("} else {\n");
            write_compound(out, else_branch, depth + 1);
            indent(out, depth);
            out.push_str("}\n");
        }
        None => out.push_str("}\n"),
    }
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str(INDENT);
    }
}

fn print_expression(expression: &Expression) -> String {
    match &expression.kind {
        ExprKind::Variable(Identifier(name)) => name.clone(),
        ExprKind::Int(value) => value.to_string(),
        ExprKind::String(value) => quote(value),
        ExprKind::BinaryOp { op, lhs, rhs } => {
            let precedence = op_precedence(op);
            format!(
                "{} {} {}",
                operand(lhs, precedence, Side::Left),
                op_symbol(op),
                operand(rhs, precedence, Side::Right),
            )
        }
        ExprKind::Call { callee, args } => {
            let args = args
                .iter()
                .map(print_expression)
                .collect::<Vec<_>>()
                .join(", ");
            format!("{}({})", callee.0, args)
        }
        ExprKind::AddrOf(inner) => format!("&{}", unary_operand(inner)),
        ExprKind::Deref(inner) => format!("*{}", unary_operand(inner)),
        // `?:` groups to the right: an equal-precedence else branch needs no parentheses.
        ExprKind::Ternary { condition, if_true, if_false } => format!(
            "{} ? {} : {}",
            operand(condition, PREC_TERNARY, Side::Right),
            print_expression(if_true),
            operand(if_false, PREC_TERNARY, Side::Left),
        ),
        ExprKind::Neg(inner) => {
            let text = unary_operand(inner);
            if text.starts_with('-') {
                format!("-({text})")
            } else {
                format!("-{text}")
            }
        }
        ExprKind::Not(inner) => format!("!{}", unary_operand(inner)),
        ExprKind::Unsupported { kind } => format!("/* unsupported: {kind} */"),
    }
}

/// The operand of a prefix operator, parenthesised when it binds looser than the operator.
fn unary_operand(inner: &Expression) -> String {
    let text = print_expression(inner);
    if precedence(inner) < PREC_UNARY {
        format!("({text})")
    } else {
        text
    }
}

enum Side {
    Left,
    Right,
}

fn operand(inner: &Expression, parent: u8, side: Side) -> String {
    let text = print_expression(inner);
    let child = precedence(inner);

    let needs_parens = child < parent || (matches!(side, Side::Right) && child == parent);
    if needs_parens {
        format!("({text})")
    } else {
        text
    }
}

fn precedence(expression: &Expression) -> u8 {
    match &expression.kind {
        ExprKind::BinaryOp { op, .. } => op_precedence(op),
        ExprKind::Int(value) if *value < 0 => PREC_NEGATIVE_LITERAL,
        ExprKind::Ternary { .. } => PREC_TERNARY,
        ExprKind::AddrOf(_) | ExprKind::Deref(_) | ExprKind::Neg(_) | ExprKind::Not(_) => PREC_UNARY,
        _ => PRIMARY,
    }
}

fn op_precedence(op: &BinOp) -> u8 {
    match op {
        BinOp::Mul | BinOp::Div | BinOp::Mod => PREC_MULTIPLICATIVE,
        BinOp::Shl | BinOp::Shr => PREC_SHIFT,
        BinOp::Add | BinOp::Sub => PREC_ADDITIVE,
        BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => PREC_RELATIONAL,
        BinOp::Eq | BinOp::Ne => PREC_EQUALITY,
        BinOp::And => PREC_LOGICAL_AND,
        BinOp::Or => PREC_LOGICAL_OR,
    }
}

fn op_symbol(op: &BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%", 
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Le => "<=",
        BinOp::Ge => ">=",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
    }
}

pub(super) fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\000"),
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::build_translation_unit;

    fn lower(src: &str) -> TranslationUnit {
        build_translation_unit(src)
    }

    fn printed(src: &str) -> String {
        print(&lower(src)).expect("no unsupported nodes")
    }

    #[test]
    fn prints_a_whole_function() {
        assert_eq!(
            printed("int f(int a, int b) { int c = a + b; c = g(c, 1); return c; }"),
            "int f(int a, int b) {\n    \
                 int c = a + b;\n    \
                 c = g(c, 1);\n    \
                 return c;\n\
             }\n",
        );
    }

    #[test]
    fn empty_parameter_list_prints_as_void() {
        assert_eq!(
            printed("int f() { return 1; }"),
            "int f(void) {\n    return 1;\n}\n"
        );
    }

    #[test]
    fn functions_are_separated_by_a_blank_line() {
        assert_eq!(
            printed("int f(void) { return 1; } int g(void) { return 2; }"),
            "int f(void) {\n    return 1;\n}\n\nint g(void) {\n    return 2;\n}\n",
        );
    }

    /// Addresses and dereferences print so that re-parsing gives the same text.
    #[test]
    fn memory_expressions_round_trip() {
        let cases = [
            "*p = &x;",
            "y = *(a + i);",
            "y = *(a + i) + 1;",
            "p = &*q;",
            "*p = *q;",
            "y = *(*(a + i) + j);",
        ];
        for body in cases {
            let source = format!("void f(int *p, int *q, int *a, int x, int y, int i, int j) {{ {body} }}");
            let once = printed(&source);
            assert_eq!(printed(&once), once, "{body}");
            assert!(once.contains(body.trim_end_matches(';')), "{body}: {once}");
        }
    }

    /// Parentheses appear exactly where dropping them would change the tree,
    /// and nowhere else.
    #[test]
    fn parenthesizes_only_where_grouping_matters() {
        let cases = [
            ("1 + 2 * 3", "1 + 2 * 3"),
            ("(1 + 2) * 3", "(1 + 2) * 3"),
            ("1 - 2 - 3", "1 - 2 - 3"),
            ("1 - (2 - 3)", "1 - (2 - 3)"),
            ("1 / (2 * 3)", "1 / (2 * 3)"),
            ("1 * 2 / 3", "1 * 2 / 3"),
            ("1 % 2 % 3", "1 % 2 % 3"),
            ("1 % (2 % 3)", "1 % (2 % 3)"),
            ("1 * 2 % 3", "1 * 2 % 3"),
            ("1 * (2 % 3)", "1 * (2 % 3)"),
            ("1 + 2 % 3", "1 + 2 % 3"),
            ("(1 + 2) % 3", "(1 + 2) % 3"),
            ("((1)) + (2)", "1 + 2"),
        ];
        for (src, expected) in cases {
            let printed = printed(&format!("int f(void) {{ return {src}; }}"));
            assert_eq!(
                printed,
                format!("int f(void) {{\n    return {expected};\n}}\n")
            );
        }
    }

    /// Comparisons bind looser than arithmetic and equality looser than
    /// relational, so adding them renumbered the precedence table. These are
    /// the cases where getting that order wrong would emit text that re-parses
    /// into a different tree.
    #[test]
    fn comparison_precedence_matches_c() {
        let cases = [
            // Relational is looser than additive, so the arithmetic needs no
            // parentheses — but a comparison used *as* an operand does.
            ("a + b < c", "a + b < c"),
            ("a < b + c", "a < b + c"),
            ("(a < b) + c", "(a < b) + c"),
            // Equality is looser than relational.
            ("a == b < c", "a == b < c"),
            ("a < b == c", "a < b == c"),
            ("(a == b) < c", "(a == b) < c"),
            ("a < (b == c)", "a < (b == c)"),
            // Same precedence: left-associative, so only a right operand of
            // equal precedence needs grouping.
            ("a != b != c", "a != b != c"),
            ("a != (b != c)", "a != (b != c)"),
            ("a <= b >= c", "a <= b >= c"),
        ];

        for (src, expected) in cases {
            let printed = printed(&format!("int f(int a, int b, int c) {{ return {src}; }}"));
            assert_eq!(
                printed,
                format!("int f(int a, int b, int c) {{\n    return {expected};\n}}\n"),
                "for `{src}`",
            );
        }
    }

    /// Stage 1 models `+=` rather than desugaring it, so the printer has to
    /// emit it back as written — if it printed `a = a + 1` the round-trip
    /// would still pass while stage 1 quietly did stage 2's job.
    #[test]
    fn compound_assignment_prints_as_written() {
        assert_eq!(
            printed("int f(int a) { a += 1; a -= 2; a *= 3; a /= 4; return a; }"),
            "int f(int a) {\n    \
                 a += 1;\n    \
                 a -= 2;\n    \
                 a *= 3;\n    \
                 a /= 4;\n    \
                 return a;\n\
             }\n",
        );
    }

    #[test]
    fn increment_statements_print_postfix() {
        assert_eq!(
            printed("int f(int i) { ++i; i++; --i; i--; return i; }"),
            "int f(int i) {\n    \
                 i++;\n    \
                 i++;\n    \
                 i--;\n    \
                 i--;\n    \
                 return i;\n\
             }\n",
        );
    }

    #[test]
    fn uninitialised_declaration_and_bare_return() {
        assert_eq!(
            printed("int f(void) { int a; return; }"),
            "int f(void) {\n    int a;\n    return;\n}\n",
        );
    }

    #[test]
    fn prints_an_if_with_both_branches() {
        assert_eq!(
            printed("int f(int a) { if (a) { g(1); } else { g(2); } return 0; }"),
            "int f(int a) {\n    \
                 if (a) {\n        \
                     g(1);\n    \
                 } else {\n        \
                     g(2);\n    \
                 }\n    \
                 return 0;\n\
             }\n",
        );
    }

    /// Braces appear on a branch the source wrote without them, and an empty
    /// branch still gets its pair — `if (a);` would be a different statement.
    #[test]
    fn braceless_and_empty_branches_still_print_braces() {
        assert_eq!(
            printed("int f(int a) { if (a) return 1; return 0; }"),
            "int f(int a) {\n    if (a) {\n        return 1;\n    }\n    return 0;\n}\n",
        );
        assert_eq!(
            printed("int f(int a) { if (a) { } return 0; }"),
            "int f(int a) {\n    if (a) {\n    }\n    return 0;\n}\n",
        );
    }

    #[test]
    fn prints_negation_and_not_with_their_operand_parenthesised_when_needed() {
        let body = |expr: &str| printed(&format!("int f(int x, int a, int b) {{ return {expr}; }}"));
        let line = |expr: &str| format!("int f(int x, int a, int b) {{\n    return {expr};\n}}\n");
        assert_eq!(body("-x"), line("-x"));
        assert_eq!(body("!x"), line("!x"));
        assert_eq!(body("-(a + b)"), line("-(a + b)"));
        assert_eq!(body("!(a > b)"), line("!(a > b)"));
        assert_eq!(body("!-x"), line("!-x"));
    }

    #[test]
    fn prints_a_ternary_with_the_parentheses_its_precedence_needs() {
        let body = |expr: &str| printed(&format!("int f(int c, int d, int a, int b, int e) {{ return {expr}; }}"));
        let line = |expr: &str| format!("int f(int c, int d, int a, int b, int e) {{\n    return {expr};\n}}\n");
        for expr in [
            "c ? a : b",
            "(c ? a : b) + 1",
            "1 + (c ? a : b)",
            "c ? a : d ? b : e",
            "(c ? a : d) ? b : e",
            "c || d ? a : b",
            "c ? a : b || d",
            "c ? d ? a : b : e",
        ] {
            assert_eq!(body(expr), line(expr), "{expr}");
        }
    }

    #[test]
    fn prints_a_ternary_on_the_right_of_an_assignment_without_parentheses() {
        let printed = printed("int f(int c, int a, int b) { a = c ? a : b; return a; }");
        assert!(printed.contains("a = c ? a : b;"), "{printed}");
    }

    /// `--x` would re-parse as a decrement, so a negation of a negation keeps its parentheses.
    #[test]
    fn a_negation_of_a_negation_does_not_print_as_a_decrement() {
        let printed = printed("int f(int x) { return -(-x); }");
        assert!(printed.contains("-(-x)"), "{printed}");
    }

    /// `else if` prints as a nested `if` inside the `else` block. Uglier than
    /// the source, but the CAst has nothing distinguishing the two, and it
    /// re-parses to the same tree.
    #[test]
    fn else_if_prints_as_a_nested_if() {
        assert_eq!(
            printed("int f(int a, int b) { if (a) { g(1); } else if (b) { g(2); } }"),
            "int f(int a, int b) {\n    \
                 if (a) {\n        \
                     g(1);\n    \
                 } else {\n        \
                     if (b) {\n            \
                         g(2);\n        \
                     }\n    \
                 }\n\
             }\n",
        );
    }

    /// A loop prints like a branch, braces and all, and nests to the same
    /// indent. `while (n);` is a different statement, so an empty body keeps
    /// its pair for the same reason an empty branch does.
    #[test]
    fn prints_a_while_with_a_nested_body() {
        assert_eq!(
            printed("int f(int n) { while (n) { if (n) { n = n - 1; } } return n; }"),
            "int f(int n) {\n    \
                 while (n) {\n        \
                     if (n) {\n            \
                         n = n - 1;\n        \
                         }\n    \
                 }\n    \
                 return n;\n\
             }\n",
        );
        assert_eq!(
            printed("int f(int n) { while (n) n = n - 1; return n; }"),
            "int f(int n) {\n    while (n) {\n        n = n - 1;\n    }\n    return n;\n}\n",
        );
        assert_eq!(
            printed("int f(int n) { while (n) { } return n; }"),
            "int f(int n) {\n    while (n) {\n    }\n    return n;\n}\n",
        );
    }

    /// A single unmodelled top-level construct makes the whole unit
    /// unprintable. That is deliberate — there is no C text meaning "a typedef
    /// we could not model" — but it does mean real-world files will usually
    /// fail here, and `dump` is the tool for those.
    #[test]
    fn an_unsupported_item_makes_the_unit_unprintable() {
        let unit = lower("typedef int myint; int f(void) { return 1; }");
        let error = print(&unit).expect_err("typedefs are not modelled");
        assert_eq!(error.len(), 1);
        assert_eq!(error[0].kind, "Typedef");
    }

    /// The printer promises compilable C, so a tree that still holds an
    /// unmodelled construct is an error rather than a plausible-looking lie.
    #[test]
    fn unsupported_nodes_are_an_error_not_a_guess() {
        let unit = lower("int f(void) { goto end; return 1; }");
        let error = print(&unit).expect_err("goto is not modelled");
        assert_eq!(error.len(), 1);
        assert_eq!(error[0].kind, "Goto");
    }
}
