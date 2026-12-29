//! CAst → an indented tree, for reading and for comparing.
//!
//! Where [`print`](super::print) emits compilable C and refuses to guess at
//! anything it cannot express, this module renders whatever is in the tree —
//! `Unsupported` nodes included. It is total: every CAst has a dump.
//!
//! Two uses:
//!
//! 1. Reading a tree while debugging, without wading through `Debug` output.
//! 2. Structural equality. [`dump`] omits spans, so two trees that differ only
//!    in source position produce byte-identical output and `dump(a) == dump(b)`
//!    is the spans-ignoring comparison the round-trip property needs — with a
//!    readable diff when it fails. Use [`dump_with_spans`] when positions are
//!    the thing under test.

use super::{
    BinOp, Compound, ExprKind, Expression, Function, Identifier, Item, ItemKind, Statement,
    StmtKind, TranslationUnit,
};
use crate::span::Span;

/// Renders `unit` as a tree, without spans.
pub fn dump(unit: &TranslationUnit) -> String {
    render(&unit_node(unit, Spans::Hide))
}

/// Renders `unit` as a tree, annotating every node with its byte range.
pub fn dump_with_spans(unit: &TranslationUnit) -> String {
    render(&unit_node(unit, Spans::Show))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spans {
    Show,
    Hide,
}

/// An already-labelled node. Building this first keeps the walk over the CAst
/// separate from the box-drawing, which only needs to know how many children
/// each node has.
struct Node {
    label: String,
    children: Vec<Node>,
}

impl Node {
    fn new(label: impl Into<String>, span: Span, spans: Spans, children: Vec<Node>) -> Self {
        let mut label = label.into();
        if spans == Spans::Show {
            label.push_str(&format!(" @{}..{}", span.start, span.end));
        }
        Node { label, children }
    }

    fn leaf(label: impl Into<String>, span: Span, spans: Spans) -> Self {
        Node::new(label, span, spans, Vec::new())
    }
}

const LAST: &str = "└─ ";
const BRANCH: &str = "├─ ";
const GAP: &str = "   ";
const TRUNK: &str = "│  ";

fn render(root: &Node) -> String {
    let mut out = String::new();
    out.push_str(&root.label);
    out.push('\n');
    write_children(&mut out, root, "");
    out
}

fn write_children(out: &mut String, node: &Node, prefix: &str) {
    let Some(last) = node.children.len().checked_sub(1) else {
        return;
    };

    for (index, child) in node.children.iter().enumerate() {
        let is_last = index == last;
        out.push_str(prefix);
        out.push_str(if is_last { LAST } else { BRANCH });
        out.push_str(&child.label);
        out.push('\n');

        let deeper = format!("{prefix}{}", if is_last { GAP } else { TRUNK });
        write_children(out, child, &deeper);
    }
}

fn unit_node(unit: &TranslationUnit, spans: Spans) -> Node {
    let items = unit
        .items
        .iter()
        .map(|item| item_node(item, spans))
        .collect();
    Node::new("TranslationUnit", unit.span, spans, items)
}

/// A function `Item` renders as its `Function` directly. The two carry the same
/// span and the same information, so a separate `Item` level would only add a
/// line of noise to every dump.
fn item_node(item: &Item, spans: Spans) -> Node {
    match &item.kind {
        ItemKind::Function(function) => function_node(function, spans),
        ItemKind::Unsupported { kind } => {
            Node::leaf(format!("Unsupported item {kind}"), item.span, spans)
        }
    }
}

fn function_node(function: &Function, spans: Spans) -> Node {
    // Parameters are `Identifier`s, not nodes — they carry no span of their
    // own, so they belong in the label rather than as children.
    let params = function
        .params
        .iter()
        .map(|Identifier(name)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    Node::new(
        format!("Function {} params: [{params}]", function.name.0),
        function.span,
        spans,
        vec![compound_node(&function.body, spans)],
    )
}

fn compound_node(compound: &Compound, spans: Spans) -> Node {
    labelled_compound_node(compound, "Compound", spans)
}

/// An `if` branch and a loop body are `Compound`s too, but labelling both `if`
/// branches `Compound` would leave a reader counting children to tell them
/// apart — and a missing `else` invisible.
fn labelled_compound_node(compound: &Compound, label: &str, spans: Spans) -> Node {
    let statements = compound
        .statements
        .iter()
        .map(|statement| statement_node(statement, spans))
        .collect();
    Node::new(label, compound.span, spans, statements)
}

fn statement_node(statement: &Statement, spans: Spans) -> Node {
    let (label, children) = match &statement.kind {
        StmtKind::Declaration { name, value } => (
            format!("Declaration {}", name.0),
            value
                .iter()
                .map(|value| expression_node(value, spans))
                .collect(),
        ),
        StmtKind::Assign { lhs, rhs } => (
            "Assign".to_string(),
            vec![expression_node(lhs, spans), expression_node(rhs, spans)],
        ),
        // Labelled `CompoundAssign Add`, not `BinaryOp Add`: the two are
        // different nodes, and `dump` equality is what the round-trip property
        // compares with, so it has to be able to tell them apart.
        StmtKind::CompoundAssign { op, lhs, rhs } => (
            format!("CompoundAssign {}", op_name(&op.to_binop())),
            vec![expression_node(lhs, spans), expression_node(rhs, spans)],
        ),
        StmtKind::IncDec { op, target } => (
            format!("IncDec {op:?}"),
            vec![expression_node(target, spans)],
        ),
        StmtKind::ExprStmt(value) => ("ExprStmt".to_string(), vec![expression_node(value, spans)]),
        StmtKind::Return(value) => (
            "Return".to_string(),
            value
                .iter()
                .map(|value| expression_node(value, spans))
                .collect(),
        ),
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let mut children = vec![
                expression_node(condition, spans),
                labelled_compound_node(then_branch, "Then", spans),
            ];
            children.extend(
                else_branch
                    .iter()
                    .map(|branch| labelled_compound_node(branch, "Else", spans)),
            );
            ("If".to_string(), children)
        }
        StmtKind::Break => ("Break".to_string(), Vec::new()),
        StmtKind::Continue => ("Continue".to_string(), Vec::new()),
        StmtKind::DoWhile { body, condition } => (
            "DoWhile".to_string(),
            vec![
                labelled_compound_node(body, "Body", spans),
                expression_node(condition, spans),
            ],
        ),
        StmtKind::While { condition, body } => (
            "While".to_string(),
            vec![
                expression_node(condition, spans),
                labelled_compound_node(body, "Body", spans),
            ],
        ),
        // Each clause is a labelled child, so an omitted one is visibly absent
        // rather than shifting its siblings' positions.
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => {
            let clause = |label: &str, statements: &[Statement]| {
                Node::new(
                    label,
                    statement.span,
                    spans,
                    statements
                        .iter()
                        .map(|s| statement_node(s, spans))
                        .collect(),
                )
            };
            let mut children = vec![clause("Init", init)];
            children.extend(
                condition.iter().map(|c| {
                    Node::new("Condition", c.span, spans, vec![expression_node(c, spans)])
                }),
            );
            children.push(clause("Step", step));
            children.push(labelled_compound_node(body, "Body", spans));
            ("For".to_string(), children)
        }
        StmtKind::Unsupported { kind } => (format!("Unsupported statement {kind}"), Vec::new()),
    };

    Node::new(label, statement.span, spans, children)
}

fn expression_node(expression: &Expression, spans: Spans) -> Node {
    let span = expression.span;
    match &expression.kind {
        ExprKind::Variable(Identifier(name)) => Node::leaf(format!("Variable {name}"), span, spans),
        ExprKind::Int(value) => Node::leaf(format!("Int {value}"), span, spans),
        ExprKind::String(value) => Node::leaf(format!("String {}", quote(value)), span, spans),
        ExprKind::BinaryOp { op, lhs, rhs } => Node::new(
            format!("BinaryOp {}", op_name(op)),
            span,
            spans,
            vec![expression_node(lhs, spans), expression_node(rhs, spans)],
        ),
        ExprKind::Call { callee, args } => Node::new(
            format!("Call {}", callee.0),
            span,
            spans,
            args.iter().map(|arg| expression_node(arg, spans)).collect(),
        ),
        ExprKind::AddrOf(inner) => {
            Node::new("AddrOf".to_string(), span, spans, vec![expression_node(inner, spans)])
        }
        ExprKind::Deref(inner) => {
            Node::new("Deref".to_string(), span, spans, vec![expression_node(inner, spans)])
        }
        ExprKind::Neg(inner) => {
            Node::new("Neg".to_string(), span, spans, vec![expression_node(inner, spans)])
        }
        ExprKind::Ternary { condition, if_true, if_false } => Node::new(
            "Ternary".to_string(),
            span,
            spans,
            vec![
                expression_node(condition, spans),
                expression_node(if_true, spans),
                expression_node(if_false, spans),
            ],
        ),
        ExprKind::Not(inner) => {
            Node::new("Not".to_string(), span, spans, vec![expression_node(inner, spans)])
        }
        ExprKind::Unsupported { kind } => {
            Node::leaf(format!("Unsupported expression {kind}"), span, spans)
        }
    }
}

fn op_name(op: &BinOp) -> &'static str {
    match op {
        BinOp::Add => "Add",
        BinOp::Sub => "Sub",
        BinOp::Mul => "Mul",
        BinOp::Div => "Div",
        BinOp::Mod => "Mod",
        BinOp::Shl => "Shl",
        BinOp::Shr => "Shr",
        BinOp::Lt => "Lt",
        BinOp::Gt => "Gt",
        BinOp::Le => "Le",
        BinOp::Ge => "Ge",
        BinOp::Eq => "Eq",
        BinOp::Ne => "Ne",
        BinOp::And => "And",
        BinOp::Or => "Or",
    }
}

/// Escapes as C would, so a string literal never introduces a newline that
/// would be read as another line of the tree.
fn quote(value: &str) -> String {
    super::print::quote(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translate::build_translation_unit;

    fn lower(src: &str) -> TranslationUnit {
        build_translation_unit(src)
    }

    fn dumped(src: &str) -> String {
        dump(&lower(src))
    }

    #[test]
    fn dumps_a_whole_function() {
        assert_eq!(
            dumped("int f(int a, int b) { int c = a + b; c = g(c, 1); return c; }"),
            "\
TranslationUnit
└─ Function f params: [a, b]
   └─ Compound
      ├─ Declaration c
      │  └─ BinaryOp Add
      │     ├─ Variable a
      │     └─ Variable b
      ├─ Assign
      │  ├─ Variable c
      │  └─ Call g
      │     ├─ Variable c
      │     └─ Int 1
      └─ Return
         └─ Variable c
",
        );
    }

    /// Nesting on the left and on the right, so both the `│` trunk and the
    /// blank gap under a last child are exercised.
    #[test]
    fn nested_expressions_indent_under_their_parent() {
        assert_eq!(
            dumped("int f(void) { return (1 - 2) * (3 + 4); }"),
            "\
TranslationUnit
└─ Function f params: []
   └─ Compound
      └─ Return
         └─ BinaryOp Mul
            ├─ BinaryOp Sub
            │  ├─ Int 1
            │  └─ Int 2
            └─ BinaryOp Add
               ├─ Int 3
               └─ Int 4
",
        );
    }

    /// Nodes whose optional child is absent print as leaves, not as a parent
    /// with an empty branch.
    #[test]
    fn absent_optional_children_leave_no_branch() {
        assert_eq!(
            dumped("int f(void) { int a; return; }"),
            "\
TranslationUnit
└─ Function f params: []
   └─ Compound
      ├─ Declaration a
      └─ Return
",
        );
    }

    /// Unlike `print`, which errors on an unmodelled construct, the dump shows
    /// it — seeing where lowering gave up is the point of reading a dump.
    #[test]
    fn unsupported_nodes_are_shown_not_an_error() {
        assert_eq!(
            dumped("int f(void) { goto end; return 1; }"),
            "\
TranslationUnit
└─ Function f params: []
   └─ Compound
      ├─ Unsupported statement Goto
      └─ Return
         └─ Int 1
",
        );
    }

    /// Every operator gets a distinct label — two operators sharing one would
    /// make `dump` equality blind to the difference between them, and `dump`
    /// equality is what the round-trip property is checked with.
    #[test]
    fn every_operator_has_its_own_label() {
        let cases = [
            ("a + b", "Add"),
            ("a - b", "Sub"),
            ("a * b", "Mul"),
            ("a / b", "Div"),
            ("a % b", "Mod"),
            ("a < b", "Lt"),
            ("a > b", "Gt"),
            ("a <= b", "Le"),
            ("a >= b", "Ge"),
            ("a == b", "Eq"),
            ("a != b", "Ne"),
        ];

        let mut labels = std::collections::HashSet::new();
        for (src, expected) in cases {
            let dumped = dumped(&format!("int f(int a, int b) {{ return {src}; }}"));
            assert!(
                dumped.contains(&format!("BinaryOp {expected}")),
                "`{src}` did not dump as `BinaryOp {expected}`:\n{dumped}"
            );
            assert!(labels.insert(expected), "`{expected}` is used twice");
        }
    }

    /// A compound assignment must not dump like the `Assign` plus `BinaryOp`
    /// it desugars into, or `dump` equality could not tell a tree stage 2 has
    /// rewritten from one it has not.
    #[test]
    fn compound_assignment_is_one_node_not_two() {
        assert_eq!(
            dumped("int f(int a) { a += 1; }"),
            "\
TranslationUnit
└─ Function f params: [a]
   └─ Compound
      └─ CompoundAssign Add
         ├─ Variable a
         └─ Int 1
",
        );
        assert_ne!(
            dumped("int f(int a) { a += 1; }"),
            dumped("int f(int a) { a = a + 1; }"),
        );
    }

    /// Branches are labelled rather than left as two `Compound`s, so which is
    /// which reads off the tree instead of off the child count.
    #[test]
    fn if_branches_are_labelled() {
        assert_eq!(
            dumped("int f(int a) { if (a) { g(1); } else { g(2); } }"),
            "\
TranslationUnit
└─ Function f params: [a]
   └─ Compound
      └─ If
         ├─ Variable a
         ├─ Then
         │  └─ ExprStmt
         │     └─ Call g
         │        └─ Int 1
         └─ Else
            └─ ExprStmt
               └─ Call g
                  └─ Int 2
",
        );
    }

    /// A loop body is labelled `Body`, so a `While` reads the same way an `If`
    /// does: the condition first, then the named block.
    #[test]
    fn a_loop_body_is_labelled() {
        assert_eq!(
            dumped("int f(int n) { while (n < 2) { g(n); } }"),
            "\
TranslationUnit
└─ Function f params: [n]
   └─ Compound
      └─ While
         ├─ BinaryOp Lt
         │  ├─ Variable n
         │  └─ Int 2
         └─ Body
            └─ ExprStmt
               └─ Call g
                  └─ Variable n
",
        );
    }

    /// An `if` with no `else` has two children, not three — the absent branch
    /// leaves no empty `Else` node behind.
    #[test]
    fn an_absent_else_leaves_no_branch() {
        assert_eq!(
            dumped("int f(int a) { if (a) { g(1); } }"),
            "\
TranslationUnit
└─ Function f params: [a]
   └─ Compound
      └─ If
         ├─ Variable a
         └─ Then
            └─ ExprStmt
               └─ Call g
                  └─ Int 1
",
        );
    }

    /// A literal newline in a string would otherwise be read as another line
    /// of the tree.
    ///
    /// Built by hand: `lower` does not produce `ExprKind::String` yet — string
    /// literals still become `Unsupported` — so there is no source text that
    /// reaches this branch.
    #[test]
    fn string_literals_are_escaped() {
        let span = Span::new(0, 0);
        let unit = TranslationUnit {
            items: vec![Item::new(
                ItemKind::Function(Function {
                    name: Identifier("f".to_string()),
                    params: Vec::new(),
                    body: Compound {
                        statements: vec![Statement::new(
                            StmtKind::Return(Some(Expression::new(
                                ExprKind::String("a\nb".to_string()),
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

        assert_eq!(
            dump(&unit),
            "\
TranslationUnit
└─ Function f params: []
   └─ Compound
      └─ Return
         └─ String \"a\\nb\"
",
        );
    }

    /// The property the round-trip test will lean on: same tree, different
    /// positions, identical dump.
    #[test]
    fn dump_ignores_spans_but_dump_with_spans_does_not() {
        let tight = lower("int f(void){return 1+2;}");
        let loose = lower("int f ( void )\n{\n    return 1 + 2;\n}\n");

        assert_eq!(dump(&tight), dump(&loose));
        assert_ne!(dump_with_spans(&tight), dump_with_spans(&loose));
    }

    #[test]
    fn spans_annotate_every_node() {
        assert_eq!(
            dump_with_spans(&lower("int f(void) { return 1; }")),
            "\
TranslationUnit @0..25
└─ Function f params: [] @0..25
   └─ Compound @12..25
      └─ Return @14..23
         └─ Int 1 @21..22
",
        );
    }

    #[test]
    fn an_empty_unit_is_a_lone_root() {
        assert_eq!(dumped(""), "TranslationUnit\n");
    }

    /// Top-level constructs stage 1 does not model appear in the dump, in
    /// source order, alongside the functions.
    #[test]
    fn unsupported_items_appear_beside_functions() {
        assert_eq!(
            dumped("typedef int myint;\nint x = 1;\nint f(void) { return 1; }"),
            "\
TranslationUnit
├─ Unsupported item Typedef
├─ Unsupported item Decl
└─ Function f params: []
   └─ Compound
      └─ Return
         └─ Int 1
",
        );
    }
}
