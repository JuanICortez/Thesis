//! The round-trip property: `lower(parse(print(ast))) ≡ ast`.
//!
//! This is the safety net under stage 1. Hand-written expected trees only
//! check the cases someone thought to write down; the round-trip checks that
//! whatever `lower` produced survives a trip through real C text and a real
//! parse — which is what catches lowering silently dropping, reordering, or
//! regrouping a construct. The `int f(void)` bug that made every
//! `(void)`-prototyped function invisible was exactly this shape.
//!
//! Equality is `dump`, which omits spans: re-parsing printed C moves every
//! byte offset, so spans cannot be part of the comparison. When it fails, the
//! two dumps diff as readable trees.
//!
//! An integration test rather than a unit one, because the property spans
//! `lower`, `print`, and `dump` and only uses their public API.

use csearch_core::cast::{
    dump, print, Compound, ExprKind, Expression, Function, Identifier, Item, ItemKind, Statement,
    StmtKind, TranslationUnit,
};
use csearch_core::translate::build_translation_unit;
use csearch_core::span::Span;

fn lower(src: &str) -> TranslationUnit {
    build_translation_unit(src)
}

/// Asserts the property for one tree, and returns the printed C.
///
/// Also checks that printing is idempotent — `print(lower(print(ast)))` is the
/// same text. Structural equality alone would tolerate a printer that emitted
/// different-but-equivalent text on each pass, which would make printed C
/// useless as golden-test output.
fn assert_round_trips(original: &TranslationUnit) -> String {
    let printed = match print(original) {
        Ok(printed) => printed,
        Err(unsupported) => panic!(
            "round-trip input must be fully modelled, but lowering gave up on: {:?}",
            unsupported.iter().map(|u| &u.kind).collect::<Vec<_>>()
        ),
    };

    let reparsed = lower(&printed);
    assert_eq!(
        dump(original),
        dump(&reparsed),
        "tree changed on round-trip through:\n{printed}"
    );

    let reprinted = print(&reparsed).expect("a round-tripped tree still prints");
    assert_eq!(printed, reprinted, "printing is not idempotent");

    printed
}

fn assert_source_round_trips(src: &str) -> String {
    assert_round_trips(&lower(src))
}

/// One case per construct `lower` models, plus the groupings that are easy to
/// get wrong. Every entry must survive `print` — an `Unsupported` node here is
/// a failure, not a skip, so this list also pins what stage 1 covers.
#[test]
fn every_modelled_construct_round_trips() {
    let corpus = [
        // Function shapes.
        "int f(void) { return 1; }",
        "int f() { return 1; }",
        "int f(int a) { return a; }",
        "int f(int a, int b, int c) { return a; }",
        "int f(void) { return 1; } int g(int a) { return a; } int h(void) { return 2; }",
        // Statements.
        "int f(void) { int a; return; }",
        "int f(void) { int a = 1; a = 2; return a; }",
        "int f(int a) { g(a); return a; }",
        "int f(void) { return; }",
        // Loops: every clause present, absent, and comma-separated.
        "int f(int n) { for (int i = 0; i < n; i++) { g(i); } return 0; }",
        "int f(void) { for (;;) { g(1); } return 0; }",
        "int f(int i, int j) { for (i = 0, j = 9; i < j; i += 2, j--) { } return 0; }",
        "int f(int n) { for (int i = 0, j = n; i < j; i++) { } return 0; }",
        "int f(int n) { do { n = n - 1; } while (n > 0); return n; }",
        "int f(int n) { do { while (n) { n--; } } while (n); return n; }",
        "int f(int n) { while (n) { if (n > 5) { break; } if (n < 2) { continue; } n--; } return n; }",
        "int f(int n) { for (; n; n--) { if (n) continue; } return 0; }",
        "int f(int n) { do { if (n) break; } while (n); return n; }",
        // Calls.
        "int f(void) { return g(); }",
        "int f(int a) { return g(a, 1, h(a)); }",
        // Every operator.
        "int f(int a, int b) { return a + b; }",
        "int f(int a, int b) { return a - b; }",
        "int f(int a, int b) { return a * b; }",
        "int f(int a, int b) { return a / b; }",
        "int f(int a, int b) { return a % b; }",
        "int f(int a, int b) { return a << b; }",
        "int f(int a, int b) { return a >> b; }",
        "int f(int a, int b) { return a < b; }",
        "int f(int a, int b) { return a > b; }",
        "int f(int a, int b) { return a <= b; }",
        "int f(int a, int b) { return a >= b; }",
        "int f(int a, int b) { return a == b; }",
        "int f(int a, int b) { return a != b; }",
        // Comparisons against arithmetic and against each other, since they
        // sit at two precedence levels of their own below `+`.
        "int f(int a, int b, int c) { return a + b < c; }",
        "int f(int a, int b, int c) { return (a < b) + c; }",
        "int f(int a, int b, int c) { return a == b < c; }",
        "int f(int a, int b, int c) { return (a == b) < c; }",
        "int f(int a, int b, int c) { return a < (b == c); }",
        "int f(int a, int b, int c) { return a != b != c; }",
        "int f(int a, int b, int c) { return a != (b != c); }",
        "int f(int a, int b) { return a * 2 <= b / 3; }",
        // Precedence and associativity — the cases where a printer that
        // parenthesised too little or too much would change the tree.
        "int f(void) { return 1 + 2 * 3; }",
        "int f(void) { return (1 + 2) * 3; }",
        "int f(void) { return 1 - 2 - 3; }",
        "int f(void) { return 1 - (2 - 3); }",
        "int f(void) { return 1 / 2 / 3; }",
        "int f(void) { return 1 / (2 * 3); }",
        "int f(void) { return 1 % 2 % 3; }",
        "int f(void) { return 1 % (2 % 3); }",
        "int f(void) { return 1 + 2 % 3; }",
        "int f(void) { return (1 + 2) % 3; }",
        "int f(void) { return 1 * 2 % 3 / 4; }",
        "int f(void) { return 1 * (2 % 3); }",
        "int f(void) { return 1 << 2 << 3; }",
        "int f(void) { return 1 << (2 << 3); }",
        "int f(void) { return 1 >> 2 >> 3; }",
        "int f(void) { return 1 >> (2 >> 3); }",
        "int f(void) { return 1 << 2 >> 3; }",
        "int f(void) { return 1 + 2 << 3; }",
        "int f(void) { return 1 + (2 << 3); }",
        "int f(void) { return 1 << 2 + 3; }",
        "int f(void) { return (1 << 2) + 3; }",
        "int f(void) { return 1 * 2 << 3; }",
        "int f(void) { return 1 * (2 << 3); }",
        "int f(void) { return 1 << 2 < 3; }",
        "int f(void) { return 1 << (2 < 3); }",
        "int f(void) { return (1 + 2) * (3 - 4) / (5 + 6); }",
        "int f(void) { return ((1)) + (2); }",
        // Compound assignment, which stage 1 models and stage 2 desugars. The
        // round trip is what pins that stage 1 has not desugared it early:
        // `a = a + 1` and `a += 1` dump differently, so a printer or lowerer
        // that collapsed one into the other would fail here.
        "int f(int a) { a += 1; return a; }",
        "int f(int a) { a -= 1; return a; }",
        "int f(int a) { a *= 2; return a; }",
        "int f(int a) { a /= 2; return a; }",
        "int f(int a, int b) { a += b * 2 + 1; return a; }",
        "int f(int a) { a += g(a); return a; }",
        // `i++` as a statement; `++i` prints back as `i++`, the same node.
        "int f(int i) { i++; return i; }",
        "int f(int i) { ++i; return i; }",
        "int f(int i) { i--; --i; return i; }",
        // Integer literals normalise to decimal on the way out, so the second
        // pass parses different text than the first and must still agree.
        "int f(void) { return 0x1f + 010 + 42; }",
        // `if`. The printer always emits braces, so the braceless and
        // `else if` forms parse back from *different* text than they were
        // written as — which is exactly the case worth pinning.
        "int f(int a) { if (a) { return 1; } return 0; }",
        "int f(int a) { if (a) { return 1; } else { return 2; } }",
        "int f(int a) { if (a) return 1; return 0; }",
        "int f(int a) { if (a) return 1; else return 2; }",
        "int f(int a, int b) { if (a) { g(1); } else if (b) { g(2); } else { g(3); } return 0; }",
        "int f(int a, int b) { if (a) { if (b) { g(1); } else { g(2); } } return 0; }",
        // An empty branch has to keep its braces: `if (a);` is a different
        // statement, and `if (a)` alone does not parse.
        "int f(int a) { if (a) { } return 0; }",
        "int f(int a) { if (a) { } else { } return 0; }",
        // A condition is an ordinary expression, parentheses and all — and now
        // that comparisons lower, the shape almost every real `if` has.
        "int f(int a) { if (a < 10) { return 1; } return 0; }",
        "int f(int a, int b) { if (a == b) { return 1; } else { return 2; } }",
        "int f(int a, int b) { if (a + b) { return 1; } return 0; }",
        "int f(int a) { if (g(a)) { return 1; } return 0; }",
        "int f(int a, int b) { if ((a + b) * a) { return 1; } return 0; }",
        // Declarations and assignments inside a branch, since a branch is a
        // statement list like any other.
        "int f(int a) { if (a) { int b = a; b = b + 1; return b; } return 0; }",
        // `while`. Same braces-always printing as `if`, so the braceless form
        // again re-parses from different text than it was written as.
        "int f(int n) { while (n) { n = n - 1; } return n; }",
        "int f(int n) { while (n) n = n - 1; return n; }",
        "int f(int n) { while (n < 10) { n = n + 1; } return n; }",
        "int f(int n) { while (n) { } return n; }",
        // Loops and branches nested in each other, in both orders — the shape
        // stage 3's write-set walk recurses through.
        "int f(int n) { while (n) { if (n) { n = n - 1; } else { n = 0; } } return n; }",
        "int f(int n) { if (n) { while (n) { n = n - 1; } } return n; }",
        "int f(int n) { while (n) { while (n) { n = n - 1; } } return n; }",
        // A declaration inside a loop body, which is what `hoist_declarations`
        // has to lift out without hoisting the initializer with it.
        "int f(int n) { while (n) { int a = g(n); n = n - a; } return n; }",
    ];

    for src in corpus {
        assert_source_round_trips(src);
    }
}

/// A tree with no functions is the degenerate case at both ends: `print`
/// produces the empty string and `lower` must read it back as an empty unit.
#[test]
fn an_empty_unit_round_trips() {
    assert_eq!(assert_source_round_trips(""), "");
}

/// Built by hand because no C source lowers to a negative `Int` today — unary
/// minus is still `Unsupported`. Constant folding in stage 2 will produce
/// them, and `1 - -2` has to print with parentheses to survive re-parsing, so
/// the property is worth pinning before the producer exists.
#[test]
fn negative_literals_round_trip() {
    let span = Span::new(0, 0);
    let negative = |value: i64| Expression::boxed(ExprKind::Int(value), span);

    let unit = TranslationUnit {
        items: vec![Item::new(
            ItemKind::Function(Function {
                name: Identifier("f".to_string()),
                params: Vec::new(),
                body: Compound {
                    statements: vec![Statement::new(
                        StmtKind::Return(Some(Expression::new(
                            ExprKind::BinaryOp {
                                op: csearch_core::cast::BinOp::Sub,
                                lhs: negative(1),
                                rhs: negative(-2),
                            },
                            span,
                        ))),
                        span,
                    )],
                    span,
                },
                span,
                storage: Default::default(),
            }),
            span,
        )],
        span,
    };

    assert_round_trips(&unit);
}

/// The property is only worth running if it can fail. Dropping the
/// parentheses from printed C must change the dump — otherwise the comparison
/// is vacuous and every test above passes for the wrong reason.
#[test]
fn the_property_has_teeth() {
    let printed = assert_source_round_trips("int f(void) { return 1 - (2 - 3); }");
    assert!(printed.contains("1 - (2 - 3)"));

    let regrouped = lower(&printed.replace("1 - (2 - 3)", "1 - 2 - 3"));
    assert_ne!(dump(&lower(&printed)), dump(&regrouped));
}
