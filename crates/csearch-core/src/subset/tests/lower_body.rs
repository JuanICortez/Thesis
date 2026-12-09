use super::*;

#[test]
fn the_order_holds_the_closure_of_the_direct_edges() {
    let (re, _) = lowered_fn("int f(int x, int y) { x = 1; y = x; x = 2; return y; }");
    let expected: BTreeSet<_> = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3)].into();
    assert_eq!(pairs(body(&re)), expected);
}

#[test]
fn every_name_is_bound_once() {
    let (re, _) = lowered_fn("int f(int x, int y) { int t = x; y = t; return y; }");
    assert_eq!(multi_bind(body(&re)).slots.len(), 3);
}

#[test]
fn a_nested_declaration_of_a_parameters_name_is_one_slot() {
    let (re, _) = lowered_fn("int f(int x) { if (x) { int x = 1; } return x; }");
    assert_eq!(multi_bind(body(&re)).slots.len(), 1);
}

#[test]
fn nested_bodies_get_their_own_edges() {
    let (re, _) = lowered_fn(
            "int f(int n, int a, int b) { while (n) { if (n) { while (n) { a = b; b = 1; } } } return a; }",
        );
    let outer_body = &body(&re).children[0].children[1];
    let if_node = &outer_body.children[0];
    let then_body = &if_node.children[1];
    let inner_body = &then_body.children[0].children[1];
    assert!(pairs(outer_body).is_empty());
    assert!(pairs(then_body).is_empty());
    assert_eq!(pairs(inner_body), [(0, 1)].into());
}

#[test]
fn an_empty_function_has_an_empty_body() {
    let (re, _) = lowered_fn("int f(void) { }");
    let b = body(&re);
    assert!(multi_bind(b).elem.elements.is_empty());
    assert!(pairs(b).is_empty());
}
