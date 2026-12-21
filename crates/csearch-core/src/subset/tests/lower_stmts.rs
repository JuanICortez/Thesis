use super::*;

#[test]
fn a_declaration_stays_where_it_is_written() {
    let (with, _) = lowered_fn("int f(int x) { int y = 1; return y; }");
    assert!(matches!(body(&with).children[0].node, CSubset::Assign(..)));
    assert_eq!(body(&with).children.len(), 2);
    let (without, _) = lowered_fn("int f(int x) { g(); int y; y = 1; return y; }");
    assert!(matches!(body(&without).children[0].node, CSubset::Call(..)));
    assert!(matches!(body(&without).children[1].node, CSubset::Declare(..)));
}

#[test]
fn an_expression_statement_is_its_expression() {
    let (re, _) = lowered_fn("int f(int x) { g(x); return 0; }");
    assert!(matches!(body(&re).children[0].node, CSubset::Call(..)));
}

#[test]
fn an_if_without_else_has_an_empty_else_body() {
    let (re, _) = lowered_fn("int f(int x) { if (x) { x = 1; } return x; }");
    let if_node = &body(&re).children[0];
    assert!(matches!(if_node.node, CSubset::If(..)));
    let else_body = &if_node.children[2];
    assert!(multi_bind(else_body).elem.elements.is_empty());
    assert!(else_body.children.is_empty());
}

#[test]
fn a_while_body_uses_its_own_edges() {
    let (re, _) = lowered_fn("int f(int n, int y) { while (n) { y = n; n = 0; } return y; }");
    let while_node = &body(&re).children[0];
    assert!(matches!(while_node.node, CSubset::While(..)));
    assert_eq!(pairs(&while_node.children[1]), [(0, 1)].into());
}

#[test]
fn unsupported_and_unnormalized_constructs_are_errors() {
    let function = function_of("int f(int x) { goto end; return x; }");
    let err = lower_function(&function).unwrap_err();
    assert_eq!(err.span, function.body.statements[0].span);

    let raw = build_translation_unit("int f(int n) { for (;;) { n = 1; } return n; }");
    let err = lower_function(raw.functions().next().unwrap()).unwrap_err();
    assert_eq!(err.kind, "for");
}
