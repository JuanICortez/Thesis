use super::*;

const NESTED: &str = "(if (gt ?v ?z) (body ... (assign ?t ?v) ...) ?e)";
const THREE: &str = "void f(int a, int c, int d) { if (a > 0) { d = 1; c = a; d = 2; } }";
const ONE: &str = "void f(int a, int c) { c = a; }";
const ONE_ASSIGN: &str = "void f(int a, int c) { if (a > 0) { c = a; } }";

fn found(src: &str, pattern: &str) -> usize {
    code_base(src).search_expr(pattern).unwrap().len()
}

#[test]
fn an_if_whose_body_holds_an_assignment_among_others_matches() {
    let matches = code_base(THREE).search_expr(NESTED).unwrap();
    assert_eq!(matches.len(), 1);
    assert!(matches[0].spans[0].slice(THREE).starts_with("if (a > 0)"));
}

#[test]
fn an_if_without_that_assignment_does_not_match() {
    let src = "void f(int a, int c) { if (a > 0) { c = 1; } }";
    assert_eq!(found(src, NESTED), 0);
}

#[test]
fn a_variable_shared_with_the_condition_must_agree() {
    let src = "void f(int a, int b, int c) { if (a > 0) { c = b; } }";
    assert_eq!(found(src, NESTED), 0);
}

#[test]
fn bodies_nest() {
    let src = "void f(int a, int c, int d) { while (a > 0) { if (a > 1) { c = a; d = 2; } d = 3; } }";
    let both = "(while ?w (body ... (if (gt ?v ?z) (body ... (assign ?t ?v) ...) ?e) ...))";
    assert_eq!(found(src, both), 1);

    let src = "void f(int a, int c, int d) { while (a > 0) { if (a > 1) { c = a; d = 2; } } }";
    let inner = "(while ?w (body (if (gt ?v ?z) (body ... (assign ?t ?v) ...) ?e)))";
    assert_eq!(found(src, inner), 1);
}

#[test]
fn identical_bodies_in_two_functions_are_one_match_with_two_spans() {
    let src = format!("{THREE}\n{}", THREE.replace("void f", "void g"));
    let matches = code_base(&src).search_expr(NESTED).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].spans.len(), 2);
}

#[test]
fn an_empty_else_is_matched_by_an_ellipsis_body() {
    assert_eq!(found(ONE_ASSIGN, "(if ?c ?b (body ...))"), 1);
    assert_eq!(found(ONE_ASSIGN, "(if ?c ?b (body ... ...))"), 1);
}

#[test]
fn a_pattern_with_more_statements_than_the_body_matches_nothing() {
    let pattern = "(if ?c (body ... (assign ?a ?b) ... (assign ?d ?e) ...) ?f)";
    assert_eq!(found(ONE_ASSIGN, pattern), 0);
}

#[test]
fn an_ellipsis_outside_a_body_is_a_pattern_error() {
    let cb = code_base(ONE_ASSIGN);
    assert!(matches!(cb.search_expr("(add ... 1)"), Err(SearchError::Pattern(_))));
    assert!(matches!(cb.search_expr("..."), Err(SearchError::Pattern(_))));
}

#[test]
fn a_function_level_body_is_not_matched_yet() {
    assert_eq!(found(ONE, "(body ...)"), 0);
}
