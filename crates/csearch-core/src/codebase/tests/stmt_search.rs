use super::*;

#[test]
fn a_lone_assignment_matches_without_an_ellipsis() {
    assert_eq!(statements(ONE, &[ASSIGN]), 1);
}

#[test]
fn a_bare_pattern_must_cover_the_whole_body() {
    assert_eq!(statements(TWO, &[ASSIGN]), 0);
}

#[test]
fn a_trailing_ellipsis_only_reaches_the_start_of_a_chain() {
    assert_eq!(statements(TWO, &[ASSIGN, "..."]), 1);
}

#[test]
fn an_ellipsis_on_both_sides_finds_any_assignment() {
    assert_eq!(statements(TWO, &["...", ASSIGN, "..."]), 2);
}

#[test]
fn an_assignment_in_two_different_bodies_matches_twice() {
    let src = "void f(int a, int c) { c = a; } void g(int a, int c) { c = a + 1; }";
    assert_eq!(statements(src, &[ASSIGN]), 2);
}

#[test]
fn identical_bodies_are_one_match_because_the_egraph_shares_them() {
    let src = "void f(int a, int c) { c = a; } void g(int a, int c) { c = a; }";
    assert_eq!(statements(src, &[ASSIGN]), 1);
}

fn texts<'a>(src: &'a str, spans: &[Span]) -> Vec<&'a str> {
    spans.iter().map(|s| s.slice(src)).collect()
}

#[test]
fn same_shape_statements_each_report_every_location() {
    let matches = code_base(TWO)
        .search_statements(&["...", ASSIGN, "..."])
        .unwrap();
    assert_eq!(matches.len(), 2);
    for m in &matches {
        assert_eq!(m.spans.len(), 1);
        assert_eq!(texts(TWO, &m.spans[0]), vec!["c = a", "d = c"]);
    }
}

#[test]
fn a_sequence_reports_one_span_list_per_element() {
    let src = "void f(int a, int c, int d) { c = a; d = c + 1; }";
    let matches = code_base(src)
        .search_statements(&["(assign ?x ?y)", "(assign ?z (add ?x ?w))"])
        .unwrap();
    assert_eq!(matches.len(), 1);
    let spans = &matches[0].spans;
    assert_eq!(spans.len(), 2);
    assert_eq!(texts(src, &spans[0]), vec!["c = a"]);
    assert_eq!(texts(src, &spans[1]), vec!["d = c + 1"]);
}

#[test]
fn an_ellipsis_alone_has_no_statement_spans() {
    let matches = code_base(TWO).search_statements(&["..."]).unwrap();
    assert!(!matches.is_empty());
    assert!(matches.iter().all(|m| m.spans.is_empty()));
}

#[test]
fn the_same_assignment_in_two_functions_reports_both() {
    let src = "void f(int a, int c) { c = a; } void g(int a, int c) { c = a; }";
    let matches = code_base(src).search_statements(&[ASSIGN]).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].spans[0].len(), 2);
}

#[test]
fn a_unit_with_nothing_lowered_reports_no_spans() {
    let cb = code_base("int f(void) { goto end; return 0; }");
    assert!(cb
        .search_statements(&["...", ASSIGN, "..."])
        .unwrap()
        .is_empty());
}

#[test]
fn statements_respect_order() {
    assert_eq!(statements(TWO, &["(assign ?x ?y)", "(assign ?z ?w)"]), 1);
}

#[test]
fn an_ellipsis_alone_matches_a_body() {
    assert!(statements(TWO, &["..."]) >= 1);
}

#[test]
fn a_malformed_statement_pattern_is_an_error() {
    let result = code_base(ONE).search_statements(&["(assign ?l"]);
    assert!(matches!(result, Err(SearchError::Pattern(_))));
}

#[test]
fn an_assignment_of_a_binary_op() {
    let src = "void f(int a, int b, int c) { c = a + b; }";
    assert_eq!(statements(src, &["(assign ?l (add ?a ?b))"]), 1);
}

#[test]
fn a_unit_with_nothing_lowered_has_no_statement_matches() {
    let src = "int f(void) { goto end; return 0; }";
    assert_eq!(statements(src, &["...", ASSIGN, "..."]), 0);
}
