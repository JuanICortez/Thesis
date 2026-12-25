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

/// Compiles the C statement list `fragment` the way the Python layer does and searches `src` with it.
fn found(src: &str, fragment: &str) -> usize {
    let compiled = crate::pattern::compile_stmts_pattern(fragment).expect(fragment);
    let tokens: Vec<String> = compiled
        .items
        .iter()
        .map(|item| {
            let mut item = item.clone();
            for (slot, identifier) in &compiled.binders {
                item = item.replace(&format!("(var {slot})"), &format!("?{identifier}"));
            }
            item.replace("(call __ellipsis)", "...")
        })
        .collect();
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    code_base(src).search_statements(&refs).expect("searches").len()
}

/// A nested body in a pattern prints without edges, so only a code body with no edges between its
/// statements matches it; the edges a fragment's own classification computes never reach the search.
#[test]
fn a_nested_body_pattern_matches_only_a_code_body_without_edges() {
    let pattern = "__ellipsis(); if (__w9) { *__w0 = 1; *__w1 = 2; } __ellipsis();";
    let arrays = "void f(int x) { int a[4]; int b[4]; if (x) { a[0] = 1; b[0] = 2; } }";
    let pointers = "void f(int x, int *a, int *b) { a = g(); b = h(); if (x) { a[0] = 1; b[0] = 2; } }";
    assert_eq!(found(arrays, pattern), 1);
    assert_eq!(found(pointers, pattern), 0);
}

#[test]
fn a_store_through_a_pointer_is_found_by_its_pattern() {
    let has = "void f(int *p) { *p = 1; }";
    let other = "void f(int *p) { *p = 2; }";
    assert_eq!(found(has, "*__w0 = 1;"), 1);
    assert_eq!(found(other, "*__w0 = 1;"), 0);
}

#[test]
fn an_address_taken_by_a_call_is_found_by_its_pattern() {
    let code = "void f(void) { int x; scanf(\"%d\", &x); }";
    assert_eq!(found(code, "__ellipsis(); scanf(\"%d\", &__w0); __ellipsis();"), 1);
}

#[test]
fn an_index_in_a_pattern_matches_an_index_in_the_code() {
    let code = "void f(int *a) { a[3] = 0; }";
    assert_eq!(found(code, "__ellipsis(); __w0[__w1] = 0; __ellipsis();"), 1);
}
