//! Literals, operators and calls.

use super::reported_kinds;
use super::{first_function, lower};
use crate::cast::*;
use crate::translate::ASTBuilder;

#[test]
fn unmodelled_expressions_become_unsupported() {
    let unit = lower("int f() { return 1.5; }");
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => assert!(matches!(
            &e.kind,
            ExprKind::Unsupported { kind } if kind == "Constant"
        )),
        other => panic!("expected Return, got {other:?}"),
    }
}

/// The value of `return <literal>;` in a one-statement function.
fn returned(literal: &str) -> ExprKind {
    let unit = lower(&format!("int f() {{ return {literal}; }}"));
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => e.kind.clone(),
        other => panic!("expected Return, got {other:?}"),
    }
}

fn decode(literal: &str) -> Option<String> {
    ASTBuilder.parse_string(literal)
}

#[test]
fn a_string_literal_lowers_to_a_string() {
    assert!(matches!(returned(r#""hi""#), ExprKind::String(s) if s == "hi"));
}

#[test]
fn adjacent_string_literals_are_one_string() {
    assert!(matches!(returned(r#""a" "b""#), ExprKind::String(s) if s == "ab"));
}

#[test]
fn simple_escapes_decode_to_the_characters_they_denote() {
    let cases = [
        (r#""a\nb""#, "a\nb"),
        (r#""\t\r""#, "\t\r"),
        (r#""\\""#, "\\"),
        (r#""\"""#, "\""),
        (r#""\'\?""#, "'?"),
        (r#""\a\b\f\v""#, "\x07\x08\x0c\x0b"),
    ];
    for (literal, expected) in cases {
        assert_eq!(decode(literal).as_deref(), Some(expected), "{literal}");
    }
}

#[test]
fn an_unknown_or_dangling_escape_is_not_decoded() {
    assert_eq!(decode(r#""a\qb""#), None);
    assert_eq!(decode(r#""a\u00e9""#), None);
    // The body ends in a backslash once the quotes are stripped.
    assert_eq!(decode(r#""a\""#), None);
}

#[test]
fn prefixed_string_literals_stay_unsupported() {
    for literal in [r#"L"x""#, r#"u"x""#, r#"U"x""#, r#"u8"x""#] {
        assert!(
            matches!(returned(literal), ExprKind::Unsupported { .. }),
            "{literal}"
        );
    }
}

#[test]
fn numeric_escapes_decode_when_they_are_ascii() {
    assert_eq!(decode(r#""a\x41""#).as_deref(), Some("aA"));
    assert_eq!(decode(r#""\101""#).as_deref(), Some("A"));
    assert_eq!(decode(r#""\x41""#), decode(r#""A""#));
}

#[test]
fn numeric_escapes_above_ascii_are_not_decoded() {
    // `\xe9` is one byte in C, not the character `é`.
    assert_eq!(decode(r#""\xe9""#), None);
    assert_eq!(decode(r#""\351""#), None);
}

#[test]
fn a_nul_escape_decodes_to_a_nul_character() {
    assert_eq!(decode(r#""a\0b""#).as_deref(), Some("a\0b"));
    assert_eq!(decode(r#""\000""#).as_deref(), Some("\0"));
}

#[test]
fn octal_escapes_take_at_most_three_digits() {
    assert_eq!(decode(r#""\1011""#).as_deref(), Some("A1"));
    assert_eq!(decode(r#""\0001""#).as_deref(), Some("\u{0}1"));
}

#[test]
fn hex_escapes_take_every_following_digit() {
    // `\x41b` is the single value 0x41b, which is not ASCII.
    assert_eq!(decode(r#""\x41b""#), None);
    assert_eq!(decode(r#""\x41g""#).as_deref(), Some("Ag"));
    assert_eq!(decode(r#""\x0041""#).as_deref(), Some("A"));
    assert_eq!(decode(r#""\x""#), None);
    assert_eq!(decode(r#""\xg""#), None);
}

#[test]
fn a_nul_followed_by_a_digit_survives_a_round_trip() {
    let src = r#"int f() { return "a\0001"; }"#;
    let printed = crate::cast::print(&lower(src)).expect("printable");
    assert!(printed.contains(r#""a\0001""#), "{printed}");
    assert!(matches!(returned(r#""a\0001""#), ExprKind::String(s) if s == "a\u{0}1"));
}

#[test]
fn a_printed_string_decodes_back_to_itself() {
    let src = r#"int f() { return "a\n\t\"b\\"; }"#;
    let printed = crate::cast::print(&lower(src)).expect("printable");
    let again = lower(&printed);
    let value = |unit: &TranslationUnit| match &first_function(unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => e.kind.clone(),
        other => panic!("expected Return, got {other:?}"),
    };
    assert!(
        matches!((value(&lower(src)), value(&again)),
            (ExprKind::String(a), ExprKind::String(b)) if a == b && a == "a\n\t\"b\\")
    );
}

#[test]
fn integer_literals_parse_by_radix() {
    let unit = lower("int f() { int a = 0x1f; int b = 010; int c = 42u; int d = 1.5; }");
    let values: Vec<_> = first_function(&unit)
        .body
        .statements
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Declaration { value: Some(v), .. } => v.kind.clone(),
            other => panic!("expected initialised Declaration, got {other:?}"),
        })
        .collect();
    assert!(matches!(values[0], ExprKind::Int(31)));
    assert!(matches!(values[1], ExprKind::Int(8)));
    assert!(matches!(values[2], ExprKind::Int(42)));
    // A float is not an i64 — better unsupported than silently 0.
    assert!(matches!(&values[3], ExprKind::Unsupported { kind } if kind == "Constant"));
}

#[test]
fn arithmetic_operators_lower() {
    let cases = [
        ("a + b", BinOp::Add),
        ("a - b", BinOp::Sub),
        ("a * b", BinOp::Mul),
        ("a / b", BinOp::Div),
        ("a % b", BinOp::Mod),
        ("a << b", BinOp::Shl),
        ("a >> b", BinOp::Shr),
    ];

    for (source_op, expected) in cases {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => match &expression.kind {
                ExprKind::BinaryOp { op, .. } => assert_eq!(*op, expected, "for `{source_op}`"),
                other => panic!("expected BinaryOp for `{source_op}`, got {other:?}"),
            },
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

#[test]
fn comparison_operators_lower() {
    let cases = [
        ("a < b", BinOp::Lt),
        ("a > b", BinOp::Gt),
        ("a <= b", BinOp::Le),
        ("a >= b", BinOp::Ge),
        ("a == b", BinOp::Eq),
        ("a != b", BinOp::Ne),
    ];

    for (source_op, expected) in cases {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => match &expression.kind {
                ExprKind::BinaryOp { op, .. } => assert_eq!(*op, expected, "for `{source_op}`"),
                other => panic!("expected BinaryOp for `{source_op}`, got {other:?}"),
            },
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

#[test]
fn logical_operators_lower() {
    let cases = [("a && b", BinOp::And), ("a || b", BinOp::Or)];

    for (source_op, expected) in cases {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => match &expression.kind {
                ExprKind::BinaryOp { op, .. } => assert_eq!(*op, expected, "for `{source_op}`"),
                other => panic!("expected BinaryOp for `{source_op}`, got {other:?}"),
            },
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

#[test]
fn bitwise_operators_stay_unsupported() {
    for source_op in ["a & b", "a | b", "a ^ b"] {
        let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(expression)) => assert!(
                matches!(&expression.kind, ExprKind::Unsupported { kind } if kind == "BinaryOp"),
                "expected `{source_op}` to be unsupported, got {:?}",
                expression.kind,
            ),
            other => panic!("expected Return, got {other:?}"),
        }
    }
}

/// A missing operand is an empty `identifier`; lifting it as-is would
/// produce a variable with no name.
#[test]
fn a_missing_operand_is_unsupported_inside_its_expression() {
    let unit = lower("int f(int x) { return x + ; }");

    assert_eq!(reported_kinds(&unit), ["identifier"]);
    match &first_function(&unit).body.statements[0].kind {
        StmtKind::Return(Some(e)) => {
            assert!(matches!(&e.kind, ExprKind::BinaryOp { op: BinOp::Add, .. }))
        }
        other => panic!("expected Return, got {other:?}"),
    }
}

fn as_int(literal: &str) -> Option<i64> {
    match returned(literal) {
        ExprKind::Int(value) => Some(value),
        _ => None,
    }
}

#[test]
fn a_character_constant_lowers_to_the_integer_it_denotes() {
    let cases = [
        ("'a'", 97),
        ("'0'", 48),
        (r"'\n'", 10),
        (r"'\0'", 0),
        (r"'\x41'", 65),
        (r"'\101'", 65),
        (r"'\''", 39),
        (r"'\\'", 92),
    ];
    for (literal, expected) in cases {
        assert_eq!(as_int(literal), Some(expected), "{literal}");
    }
}

#[test]
fn a_character_constant_and_its_code_lower_to_the_same_node() {
    assert_eq!(as_int("'a'"), as_int("97"));
    assert_eq!(as_int("'a'"), as_int("0x61"));
}

#[test]
fn unrepresentable_character_constants_stay_unsupported() {
    // Multi-character, prefixed, above ASCII and malformed constants.
    for literal in ["'ab'", "L'a'", "u'a'", "U'a'", "u8'a'", r"'\xff'", r"'\377'", r"'\q'"] {
        assert!(
            matches!(returned(literal), ExprKind::Unsupported { .. }),
            "{literal}"
        );
    }
}
