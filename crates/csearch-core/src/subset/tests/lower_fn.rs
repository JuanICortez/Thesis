use super::*;

#[test]
fn renamed_functions_are_the_same_class_in_their_bodies() {
    let (eg, ids) = add_bodies(&[
        "int f(int a) { a = a + 1; return a; }",
        "int g(int b) { b = b + 1; return b; }",
    ]);
    assert!(eg.eq(&ids[0], &ids[1]));
    let (eg, roots) = add_all(&[
        "int f(int a) { a = a + 1; return a; }",
        "int g(int b) { b = b + 1; return b; }",
    ]);
    assert!(!eg.eq(&roots[0], &roots[1]), "the names are identity");
}

#[test]
fn same_name_and_equal_bodies_are_the_same_function() {
    let (eg, ids) = add_all(&[
        "int f(int a) { a = a + 1; return a; }",
        "int f(int b) { b = b + 1; return b; }",
    ]);
    assert!(eg.eq(&ids[0], &ids[1]));
}

#[test]
fn different_bodies_are_different_classes() {
    let (eg, ids) = add_bodies(&[
        "int f(int a) { a = a + 1; return a; }",
        "int f(int a) { a = a - 1; return a; }",
    ]);
    assert!(!eg.eq(&ids[0], &ids[1]));
}

#[test]
fn the_span_tree_mirrors_the_whole_function() {
    let function = function_of("int f(int n) { while (n) { if (n) { n = 0; } } return n; }");
    let (re, tree) = lower_function(&function).unwrap();
    assert_same_shape(&re, &tree);
    assert_eq!(tree.span, function.span);
    assert_eq!(tree.children[0].span, function.body.span);
}

#[test]
fn an_absent_else_equals_an_empty_else() {
    let (eg, ids) = add_bodies(&[
        "int f(int c, int x) { if (c) { x = 1; } return x; }",
        "int f(int c, int x) { if (c) { x = 1; } else { } return x; }",
    ]);
    assert!(eg.eq(&ids[0], &ids[1]));
}

#[test]
fn a_call_with_no_arguments_has_no_children() {
    let (re, _) = lowered_fn("int f(int x) { g(); return 0; }");
    let call = &body(&re).children[0];
    assert!(matches!(&call.node, CSubset::Call(c, _) if *c == Symbol::from("g")));
    assert!(call.children.is_empty());
}

#[test]
fn a_negative_literal_is_a_negative_num() {
    let (re, _) = lowered_fn("int f(void) { return -5; }");
    let ret = &body(&re).children[0];
    assert!(matches!(ret.node, CSubset::Return(..)));
    assert!(matches!(ret.children[0].node, CSubset::Num(-5)));
}
