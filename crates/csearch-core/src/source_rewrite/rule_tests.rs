//! One behaviour per rule family, observed on the rewritten text.
use super::rewrite_source;

fn rewritten(src: &str) -> String {
    rewrite_source(src).text
}

#[test]
fn incdec_statements_become_assignments() {
    let out = rewritten("int f(int i) { i++; i--; ++i; --i; return i; }");
    assert!(out.contains("i = i + 1; i = i - 1; i = i + 1; i = i - 1;"), "{out}");
}

#[test]
fn an_incdec_on_a_non_identifier_is_left_alone() {
    let src = "int f(int *arr, int i) { arr[i++]++; return i; }";
    assert_eq!(rewritten(src), "int f(int *arr, int i) { *((arr) + (i++))++; return i; }");
}

#[test]
fn a_comma_statement_splits_over_rounds() {
    let out = rewritten("int f(int a, int b, int c) { a = 1, b = 2, c = 3; return a; }");
    assert!(out.contains("a = 1; b = 2; c = 3;"), "{out}");
}

#[test]
fn a_comma_statement_in_an_unbraced_body_is_split_once_braced() {
    let out = rewritten("int f(int a, int b, int c) { if (c) a = 1, b = 2; return a; }");
    assert!(out.contains("if (c) { a = 1; b = 2; }"), "{out}");
}

#[test]
fn a_for_with_no_parts_becomes_while_one() {
    let out = rewritten("int f(void) { for (;;) { g(); } return 0; }");
    assert!(out.contains("while (1) { g(); }"), "{out}");
}

#[test]
fn a_for_without_an_init_keeps_only_the_condition_and_step() {
    let out = rewritten("int f(int n) { for (; n; n--) { g(n); } return 0; }");
    assert!(out.contains("while (n) {g(n); n = n - 1; }"), "{out}");
}

#[test]
fn a_for_without_a_step_adds_nothing_after_the_body() {
    let out = rewritten("int f(int n) { for (int i = 0; i < n;) { g(i); } return 0; }");
    assert!(out.contains("int i = 0; while (i < n) { g(i); }"), "{out}");
}

#[test]
fn comma_init_and_comma_step_become_statements() {
    let out = rewritten("int f(int n) { int i; int j; for (i = 0, j = n; i < j; i++, j--) { } return 0; }");
    assert!(out.contains("i = 0; j = n; while (i < j) { i = i + 1; j = j - 1; }"), "{out}");
}

#[test]
fn an_unbraced_for_body_is_braced_first() {
    let out = rewritten("int f(int n) { for (int i = 0; i < n; i++) g(i); return 0; }");
    assert!(out.contains("while (i < n) {g(i); i = i + 1; }"), "{out}");
}

#[test]
fn a_continue_that_targets_the_loop_gets_the_step_in_every_branch() {
    let out = rewritten("int f(int n) { for (; n; n--) { if (n) { continue; } else { continue; } } return 0; }");
    assert_eq!(out.matches("n = n - 1; /*csearch:step*/ continue;").count(), 2, "{out}");
}

#[test]
fn a_continue_for_a_nested_loop_is_left_alone() {
    let out = rewritten("int f(int n) { for (; n; n--) { while (n) { continue; } } return 0; }");
    assert!(out.contains("while (n) { continue; }"), "{out}");
}

#[test]
fn a_continue_in_a_switch_inside_a_for_gets_the_step() {
    let out = rewritten("int f(int n) { for (int i = 0; i < n; i++) { switch (i) { case 1: continue; } } return 0; }");
    assert!(out.contains("{ i = i + 1; /*csearch:step*/ continue; }"), "{out}");
}

fn lowered_functions(src: &str) -> usize {
    crate::pipeline::lower_source(src).lowered
}

#[test]
fn a_trailing_comment_or_directive_in_a_for_body_keeps_the_step_and_the_brace() {
    for src in [
        "int f(int n){ for (int i=0;i<n;i++) {\n g(i); // trailing\n }\n return 0; }",
        "int f(int n){ for (int i=0;i<n;i++) {\n g(i);\n // own line\n }\n return 0; }",
        "int f(int n){ for (int i=0;i<n;i++) {\n g(i);\n#ifdef X\n h(i);\n#endif\n }\n return 0; }",
    ] {
        let out = rewritten(src);
        assert!(out.lines().any(|l| l.trim_start().starts_with("i = i + 1;")), "{out}");
        assert_eq!(out.matches('{').count(), out.matches('}').count(), "{out}");
    }
    let src = "int f(int n){ for (int i=0;i<n;i++) {\n g(i); // trailing\n }\n return 0; }";
    assert_eq!(lowered_functions(src), 1);
}

#[test]
fn a_for_under_an_unbraced_parent_is_still_rewritten() {
    for src in [
        "int f(int n){ if (n) for(int i=0;i<n;i++){g(i);} return 0; }",
        "int f(int n){ if (n) { g(n); } else for(int i=0;i<n;i++){g(i);} return 0; }",
        "int f(int n){ while (n) for(int i=0;i<n;i++){g(i);} return 0; }",
        "int f(int n){ do for(;n;){ g(n); } while(n); return 0; }",
    ] {
        assert_eq!(lowered_functions(src), 1, "{src}\n  -> {}", rewritten(src));
    }
}

#[test]
fn a_users_own_step_before_a_continue_does_not_count_as_the_loop_step() {
    for src in [
        "int f(int n) { for (; n; n--) { n--; continue; } return 0; }",
        "int f(int n) { for (; n; n--) { n--; /*c*/ continue; } return 0; }",
    ] {
        let out = rewritten(src);
        // the user's decrement, the inserted step, and the step at the end of the body
        assert_eq!(out.matches("n = n - 1;").count(), 3, "{out}");
    }
}

#[test]
fn a_long_comma_chain_reaches_a_fixed_point() {
    let chain = vec!["a++"; 40].join(", ");
    let src = format!("int f(int a) {{ {chain}; return a; }}");
    assert!(rewrite_source(&src).reached_fixed_point);
    assert_eq!(lowered_functions(&src), 1);
}

#[test]
fn every_unbraced_body_is_braced() {
    let out = rewritten("int f(int n) { if (n) g(); else if (n > 1) h(); else k(); while (n) n--; do n++; while (n < 3); return 0; }");
    assert!(out.contains("if (n) { g(); } else { if (n > 1) { h(); } else { k(); } }"), "{out}");
    assert!(out.contains("while (n) { n = n - 1; }"), "{out}");
    assert!(out.contains("while (n < 3) { n = n + 1; }"), "{out}");
}

/// The CAst printer's text for the rewritten `return <expr>;` of a function over pointers `a`, `p` and ints.
fn printed_return(expr: &str) -> String {
    let out = rewritten(&format!("int f(int *a, int *p, int *b, int i, int j, int x) {{ return {expr}; }}"));
    let unit = crate::translate::build_translation_unit(&out);
    let text = crate::cast::print::print(&unit).unwrap_or_else(|u| panic!("{expr}: {u:?} in {out}"));
    text.lines().find(|l| l.contains("return")).expect("a return").trim().to_string()
}

#[test]
fn an_index_becomes_a_dereferenced_sum() {
    assert_eq!(rewritten("int f(int *a, int i) { return a[i]; }"), "int f(int *a, int i) { return *((a) + (i)); }");
}

#[test]
fn nested_indexing_rewrites_every_level() {
    assert_eq!(printed_return("a[i][j]"), "return *(*(a + i) + j);");
    assert_eq!(printed_return("a[b[i]]"), "return *(a + *(b + i));");
}

#[test]
fn the_rewrite_keeps_the_grouping_of_every_base_and_index() {
    assert_eq!(printed_return("(p + 1)[0]"), "return *(p + 1 + 0);");
    assert_eq!(printed_return("i[a]"), "return *(i + a);");
    assert_eq!(printed_return("a[i + j]"), "return *(a + (i + j));");
    assert_eq!(printed_return("a[i - j]"), "return *(a + (i - j));");
}

#[test]
fn a_call_base_and_a_conditional_index_keep_their_grouping() {
    assert_eq!(printed_return("g(x)[i]"), "return *(g(x) + i);");
    let out = rewritten("int f(int *a, int i) { return a[i ? 1 : 2]; }");
    assert!(out.contains("*((a) + (i ? 1 : 2))"), "{out}");
}

#[test]
fn an_array_declarator_is_not_an_index() {
    for src in ["int f(void) { int a[10]; int m[3][3]; return 0; }", "int f(int a[], int m[3][3]) { return 0; }"] {
        assert_eq!(rewritten(src), src);
    }
}

#[test]
fn a_rewritten_index_maps_back_to_the_original_text() {
    use crate::span::Span;
    let src = "int f(int *a, int i) { return a[i]; }";
    let out = rewrite_source(src);
    let start = out.text.find("*((a) + (i))").expect("the rewritten text");
    let original = out.map.to_original(Span::new(start, start + "*((a) + (i))".len()));
    assert_eq!(&src[original.start..original.end], "a[i]");
}

#[test]
fn compound_assignment_and_increment_on_a_memory_target_are_desugared() {
    let cases = [
        ("a[i] += 1;", "*((a) + (i)) = *((a) + (i)) + (1);"),
        ("*p += 2;", "*p = *p + (2);"),
        ("a[i]++;", "*((a) + (i)) = *((a) + (i)) + 1;"),
        ("(*p)--;", "(*p) = (*p) - 1;"),
    ];
    for (statement, expected) in cases {
        let out = rewritten(&format!("void f(int *a, int *p, int i) {{ {statement} }}"));
        assert!(out.contains(expected), "{statement}: {out}");
    }
}

#[test]
fn a_memory_target_with_an_effect_is_not_desugared() {
    for statement in ["a[g()] += 1;", "a[i++] += 1;", "*p++ += 1;", "a[i = 2]++;"] {
        let out = rewritten(&format!("void f(int *a, int *p, int i) {{ {statement} }}"));
        assert!(out.contains("+= 1") || out.contains("++;"), "{statement}: {out}");
    }
}
