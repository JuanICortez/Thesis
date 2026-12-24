use super::*;

#[test]
fn a_binary_operation_is_found() {
    assert_eq!(code_base(ADD).search_expr("(add ?a ?b)").unwrap().len(), 1);
}

#[test]
fn a_match_reports_where_it_is() {
    let cb = code_base(ADD);
    let matches = cb.search_expr("(add ?a ?b)").unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].spans.len(), 1);
    assert_eq!(matches[0].spans[0].slice(ADD), "a + b");
}

#[test]
fn same_shape_statements_are_one_match_with_two_spans() {
    let src = "void f(int a, int b, int c, int d) { c = a; d = b; }";
    let matches = code_base(src).search_expr("(assign ?l ?r)").unwrap();
    assert_eq!(matches.len(), 1);
    let spans = &matches[0].spans;
    assert_eq!(spans.len(), 2);
    assert!(spans[0] < spans[1]);
    assert_eq!(spans[0].slice(src), "c = a");
    assert_eq!(spans[1].slice(src), "d = b");
}

#[test]
fn a_nested_match_reports_its_own_span() {
    let src = "int f(int a) { int c; c = a * 2 + 1; return c; }";
    let matches = code_base(src).search_expr("(mul ?a ?b)").unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].spans.len(), 1);
    assert_eq!(matches[0].spans[0].slice(src), "a * 2");
}

#[test]
fn a_binary_operation_is_found_nested_in_an_assignment() {
    let cb = code_base("int f(int a) { int c; c = a * 2 + 1; return c; }");
    assert_eq!(cb.search_expr("(mul ?a ?b)").unwrap().len(), 1);
}

#[test]
fn a_pattern_with_no_match_is_empty() {
    assert!(code_base(ADD)
        .search_expr("(sub ?a ?b)")
        .unwrap()
        .is_empty());
}

#[test]
fn a_malformed_pattern_is_an_error() {
    let cb = code_base(ADD);
    for text in ["(add ?a", "", "   ", "(", "(add ?a))", ")("] {
        let result = cb.search_expr(text);
        assert!(matches!(result, Err(SearchError::Pattern(_))), "{text:?}");
    }
}

#[test]
fn substitution_patterns_are_an_error_not_a_panic() {
    let cb = code_base(ADD);
    let texts = [
        "?x[",
        "?x[?y",
        "?x[?y := ?z",
        "?x[?y := ?z]",
        "(add ?a ?b)[?a := ?b]",
    ];
    for text in texts {
        assert!(
            matches!(cb.search_expr(text), Err(SearchError::Pattern(_))),
            "{text:?}"
        );
    }
    let result = cb.search_statements(&["?x[?y := ?z]"]);
    assert!(matches!(result, Err(SearchError::Pattern(_))));
}

#[test]
fn a_repeated_variable_needs_the_same_class() {
    let same = code_base("int f(int a, int b) { return a + a; }");
    assert_eq!(same.search_expr("(add ?x ?x)").unwrap().len(), 1);
    let different = code_base("int f(int a, int b) { return a + b; }");
    assert_eq!(different.search_expr("(add ?x ?x)").unwrap().len(), 0);
}

#[test]
fn an_empty_unit_has_no_matches() {
    assert!(code_base("").search_expr("(add ?a ?b)").unwrap().is_empty());
}

fn found(src: &str, fragment: &str) -> usize {
    let compiled = crate::pattern::compile_expr_pattern(fragment).expect(fragment);
    code_base(src).search_expr(&compiled.items[0]).expect(fragment).len()
}

#[test]
fn a_call_pattern_finds_the_call_and_not_another_callee() {
    let src = "int f(int a) { return g(a, 1); }";
    assert_eq!(found(src, "g(__w0, 1)"), 1);
    assert_eq!(found(src, "h(__w0, 1)"), 0);
}

#[test]
fn a_callee_named_like_a_node_is_still_a_call() {
    assert_eq!(found("int f(int a) { return add(a, 1); }", "add(__w0, 1)"), 1);
}

#[test]
fn a_string_holding_brackets_parens_or_an_assignment_arrow_is_searchable() {
    for text in ["x[%d]", "(", "a)", "v := 1", "(call"] {
        let src = format!("int f() {{ return g(\"{text}\"); }}");
        assert_eq!(found(&src, &format!("g(\"{text}\")")), 1, "{text}");
        assert_eq!(found(&src, "g(\"other\")"), 0, "{text}");
    }
}

#[test]
fn a_bracket_outside_a_string_is_still_a_substitution_error() {
    assert!(code_base("int f() { return 1; }").search_expr("(add ?a[?b := ?c] 1)").is_err());
}
