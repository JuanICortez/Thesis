use super::*;

use std::collections::HashSet;

fn id(name: &str) -> Identifier {
    Identifier(name.to_string())
}

/// The write-set of statement `index` in the body of the first function.
fn statement_set(src: &str, index: usize) -> Summary {
    let unit = build_translation_unit(src);
    let function = unit.functions().next().expect("a function");
    of_statement(&function.body.statements[index])
}

fn named(set: &NameSet) -> HashSet<Identifier> {
    set.names().cloned().collect()
}

fn names_of(names: &[&str]) -> HashSet<Identifier> {
    names.iter().map(|n| id(n)).collect()
}

#[test]
fn both_branches_of_an_if_contribute() {
    let set = statement_set(
        "int f(int x, int y, int c) { if (c) { x = 5; } else { y = 9; } return x; }",
        0,
    );
    assert_eq!(named(&set.writes), names_of(&["x", "y"]));
    assert!(!set.effect && !set.writes.is_unbounded());
}

#[test]
fn nested_compounds_are_walked() {
    let set = statement_set(
        "int f(int a, int n) { while (n) { if (n) { a = 1; } n = n - 1; } return a; }",
        0,
    );
    assert_eq!(named(&set.writes), names_of(&["a", "n"]));
}

#[test]
fn compound_assignment_and_incdec_are_writes() {
    let set = statement_set(
        "int f(int s, int n) { while (n) { s += n; n--; } return s; }",
        0,
    );
    assert_eq!(named(&set.writes), names_of(&["s", "n"]));
}

#[test]
fn a_do_while_body_is_walked() {
    let set = statement_set("int f(int n) { do { n--; } while (n); return n; }", 0);
    assert_eq!(named(&set.writes), names_of(&["n"]));
}

#[test]
fn a_for_header_contributes_as_well_as_its_body() {
    let set = statement_set(
        "int f(int i, int s, int n) { for (i = 0; i < n; i++) { s = s + i; } return s; }",
        0,
    );
    assert_eq!(named(&set.writes), names_of(&["i", "s"]));
}

#[test]
fn reads_are_not_writes() {
    let set = statement_set("int f(int x, int y) { y = x + 1; return y; }", 0);
    assert_eq!(named(&set.writes), names_of(&["y"]));
}

#[test]
fn a_compound_with_no_assignment_writes_nothing_but_a_return_is_an_effect() {
    let set = statement_set("int f(int x, int c) { if (c) { return x; } return 0; }", 0);
    assert!(set.writes.is_empty());
    assert!(set.effect);
}

#[test]
fn a_call_writes_world_but_no_named_variable() {
    let set = statement_set("int f(int x, int c) { if (c) { g(x); } return x; }", 0);
    assert!(set.effect);
    assert!(named(&set.writes).is_empty() && !set.writes.is_unbounded());
}

#[test]
fn a_call_in_a_condition_counts() {
    let set = statement_set("int f(int x) { while (g(x)) { x = 1; } return x; }", 0);
    assert!(set.effect);
    assert_eq!(named(&set.writes), names_of(&["x"]));
}

#[test]
fn a_nested_call_in_an_argument_counts() {
    let set = statement_set("int f(int x) { x = h(g(x)); return x; }", 0);
    assert!(set.effect);
}

#[test]
fn an_unsupported_statement_may_write_anything() {
    let set = statement_set("int f(int c) { if (c) { goto end; } return 0; }", 0);
    assert!(set.writes.is_unbounded());
    assert!(set.writes.contains(&id("any_name_at_all")));
    assert!(set.effect);
}

#[test]
fn an_unsupported_expression_may_write_anything() {
    let set = statement_set("int f(int c) { if (c) { c = c++ + 1; } return c; }", 0);
    assert!(set.writes.is_unbounded());
}

#[test]
fn a_store_through_a_pointer_may_write_anything() {
    let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
    assert!(set.writes.is_unbounded());
}

#[test]
fn an_initialized_declaration_writes_its_name() {
    let set = statement_set("int f(int c) { if (c) { int t = 1; } return c; }", 0);
    assert_eq!(named(&set.writes), names_of(&["t"]));
}

#[test]
fn an_uninitialized_declaration_writes_nothing() {
    let set = statement_set("int f(int c) { if (c) { int t; } return c; }", 0);
    assert!(set.writes.is_empty());
}

#[test]
fn a_call_in_an_initializer_counts() {
    let set = statement_set("int f(int c) { int t = g(c); return t; }", 0);
    assert!(set.effect);
    assert_eq!(named(&set.writes), names_of(&["t"]));
}

#[test]
fn a_shadowing_declaration_is_recorded_under_the_shared_name() {
    let set = statement_set(
        "int f(int x) { do { int x = g(); h(x); } while (x); return 0; }",
        0,
    );
    assert_eq!(named(&set.writes), names_of(&["x"]));
    assert!(set.effect);
}

#[test]
fn a_simple_assignment_reads_its_right_side_not_its_target() {
    let set = statement_set("int f(int x, int y) { y = x + 1; return y; }", 0);
    assert_eq!(named(&set.reads), names_of(&["x"]));
    assert_eq!(named(&set.writes), names_of(&["y"]));
}

#[test]
fn a_compound_assignment_and_incdec_read_their_target() {
    let set = statement_set("int f(int s, int n) { s += n; return s; }", 0);
    assert_eq!(named(&set.reads), names_of(&["s", "n"]));
    let set = statement_set("int f(int n) { n--; return n; }", 0);
    assert_eq!(named(&set.reads), names_of(&["n"]));
}

#[test]
fn a_compound_reads_what_it_may_write() {
    let set = statement_set("int f(int c, int x) { if (c) { x = 5; } return x; }", 0);
    assert!(names_of(&["c", "x"]).is_subset(&named(&set.reads)));
}

#[test]
fn a_condition_and_a_for_header_are_read() {
    let set = statement_set(
        "int f(int i, int s, int n) { for (i = 0; i < n; i++) { s = s + i; } return s; }",
        0,
    );
    assert!(names_of(&["i", "n", "s"]).is_subset(&named(&set.reads)));
}

#[test]
fn a_return_is_an_effect() {
    let set = statement_set("int f(int x) { return x; }", 0);
    assert!(set.effect);
    assert_eq!(named(&set.reads), names_of(&["x"]));
}

#[test]
fn a_compound_holding_a_return_is_an_effect() {
    let set = statement_set("int f(int c, int x) { if (c) { return x; } return 0; }", 0);
    assert!(set.effect);
}

#[test]
fn an_unsupported_statement_touches_everything() {
    let set = statement_set("int f(int c) { if (c) { goto end; } return 0; }", 0);
    assert!(set.reads.is_unbounded() && set.writes.is_unbounded());
    assert!(set.effect);
}

#[test]
fn a_pointer_store_reads_and_writes_everything() {
    let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
    assert!(set.reads.is_unbounded() && set.writes.is_unbounded());
}
