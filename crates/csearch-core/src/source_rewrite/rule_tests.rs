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
    assert_eq!(rewritten(src), src);
}

#[test]
fn a_comma_statement_splits_over_rounds() {
    let out = rewritten("int f(int a, int b, int c) { a = 1, b = 2, c = 3; return a; }");
    assert!(out.contains("a = 1; b = 2; c = 3;"), "{out}");
}

#[test]
fn a_comma_statement_without_a_block_parent_is_left_alone() {
    let src = "int f(int a, int b, int c) { if (c) a = 1, b = 2; return a; }";
    assert_eq!(rewritten(src), src);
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
    assert_eq!(out.matches("n = n - 1; continue;").count(), 2, "{out}");
}

#[test]
fn a_continue_for_a_nested_loop_is_left_alone() {
    let out = rewritten("int f(int n) { for (; n; n--) { while (n) { continue; } } return 0; }");
    assert!(out.contains("while (n) { continue; }"), "{out}");
}

#[test]
fn a_continue_in_a_switch_inside_a_for_gets_the_step() {
    let out = rewritten("int f(int n) { for (int i = 0; i < n; i++) { switch (i) { case 1: continue; } } return 0; }");
    assert!(out.contains("{ i = i + 1; continue; }"), "{out}");
}
