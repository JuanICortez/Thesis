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
fn a_store_through_a_pointer_writes_every_pointee_inside_a_compound() {
    let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
    assert!(set.writes.is_pointee() && !set.writes.is_unbounded());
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
fn a_conditional_pointer_store_also_reads_every_pointee() {
    let set = statement_set("int f(int *p, int c) { if (c) { *p = 1; } return c; }", 0);
    assert!(set.reads.is_pointee() && set.writes.is_pointee());
}

/// The summary of statement `index` of the first function, with facts built from that function.
fn memory_summary(src: &str, index: usize) -> Summary {
    let function = function_of(src);
    let facts = crate::subset::memory::MemoryFacts::of_function(&function);
    crate::subset::summary::of_statement_with(&function.body.statements[index], &facts)
}

#[test]
fn a_store_into_a_region_writes_that_region_only() {
    let s = memory_summary("void f(int v, int i) { int a[10]; a[i] = v; }", 1);
    assert_eq!(named(&s.writes), names_of(&["*a"]));
    assert_eq!(named(&s.reads), names_of(&["a", "i", "v"]));
    assert!(!s.writes.is_pointee() && !s.effect);
}

#[test]
fn a_load_from_a_region_reads_that_region() {
    let s = memory_summary("void f(int i) { int a[10]; int y; y = a[i]; }", 2);
    assert_eq!(named(&s.writes), names_of(&["y"]));
    assert_eq!(named(&s.reads), names_of(&["a", "i", "*a"]));
}

#[test]
fn a_store_through_a_stable_pointer_writes_only_its_own_region() {
    let s = memory_summary("void f(int *p, int v) { *p = v; }", 0);
    assert!(!s.writes.is_pointee());
    assert_eq!(named(&s.writes), names_of(&["*p"]));
    assert_eq!(named(&s.reads), names_of(&["p", "v"]));
}

#[test]
fn a_load_through_a_stable_pointer_reads_only_its_own_region() {
    let s = memory_summary("void f(int *p) { int y; y = *p; }", 1);
    assert!(!s.reads.is_pointee());
    assert_eq!(named(&s.reads), names_of(&["p", "*p"]));
}

#[test]
fn a_store_through_an_assigned_pointer_writes_every_pointee() {
    let s = memory_summary("void f(int *p, int v) { p = p + 1; *p = v; }", 1);
    assert!(s.writes.is_pointee() && !s.reads.is_pointee());
    assert_eq!(named(&s.reads), names_of(&["p", "v"]));
}

#[test]
fn a_load_through_an_assigned_pointer_reads_every_pointee() {
    let s = memory_summary("void f(int *p) { int y; p = p + 1; y = *p; }", 2);
    assert!(s.reads.is_pointee() && !s.writes.is_pointee());
    assert_eq!(named(&s.writes), names_of(&["y"]));
}

#[test]
fn passing_an_address_writes_that_variable_and_is_an_effect() {
    let s = memory_summary("void f(void) { int x; scanf(\"%d\", &x); }", 1);
    assert!(s.effect && !s.writes.is_pointee());
    assert_eq!(named(&s.writes), names_of(&["x"]));
    assert!(named(&s.reads).contains(&id("x")));
}

#[test]
fn passing_an_array_touches_its_region() {
    let s = memory_summary("void f(void) { int a[4]; g(a); }", 1);
    assert_eq!(named(&s.writes), names_of(&["*a"]));
    assert!(s.effect);
}

#[test]
fn passing_a_scalar_touches_no_memory() {
    let s = memory_summary("void f(int n) { g(n); }", 0);
    assert!(!s.reads.is_pointee() && !s.writes.is_pointee());
    assert!(s.writes.is_empty());
    assert_eq!(named(&s.reads), names_of(&["n"]));
}

#[test]
fn passing_a_stable_pointer_touches_its_own_region_and_is_an_effect() {
    let s = memory_summary("void f(int *q) { g(q); }", 0);
    assert!(!s.reads.is_pointee() && !s.writes.is_pointee() && s.effect);
    assert_eq!(named(&s.writes), names_of(&["*q"]));
}

#[test]
fn passing_an_assigned_pointer_or_an_unknown_name_touches_every_pointee() {
    for (src, index) in [("void f(int *q) { q = q + 1; g(q); }", 1), ("void f(void) { g(gl); }", 0)] {
        let s = memory_summary(src, index);
        assert!(s.reads.is_pointee() && s.writes.is_pointee(), "{src}");
        assert!(s.effect, "{src}");
    }
}

#[test]
fn passing_constants_and_strings_touches_nothing() {
    let s = memory_summary("void f(void) { g(1, \"s\"); }", 0);
    assert!(s.effect && s.writes.is_empty() && s.reads.is_empty());
}

#[test]
fn taking_an_address_outside_a_call_writes_only_the_target() {
    let s = memory_summary("void f(int *p) { int y; p = &y; }", 1);
    assert_eq!(named(&s.writes), names_of(&["p"]));
    assert!(!s.reads.is_pointee() && !s.writes.is_pointee());
}

#[test]
fn passing_the_address_of_an_element_touches_its_region() {
    let s = memory_summary("void f(void) { int a[4]; g(&a[1]); }", 1);
    assert_eq!(named(&s.writes), names_of(&["*a"]));
}

#[test]
fn a_negation_or_a_not_reads_the_names_in_its_operand() {
    for source in [
        "int f(int x, int y) { y = -x; return y; }",
        "int f(int x, int y) { y = !x; return y; }",
    ] {
        let set = statement_set(source, 0);
        assert_eq!(named(&set.reads), names_of(&["x"]), "{source}");
        assert_eq!(named(&set.writes), names_of(&["y"]), "{source}");
    }
}

#[test]
fn a_negated_dereference_passed_to_a_call_gives_the_callee_no_pointer() {
    let plain = statement_set("int f(int *p, int y) { g(*p); return y; }", 0);
    let negated = statement_set("int f(int *p, int y) { g(-*p); return y; }", 0);
    assert!(plain.writes.is_pointee(), "`g(*p)` may hand the callee a pointer");
    assert!(!negated.writes.is_pointee(), "`-*p` is an integer");
    assert!(negated.effect);
}

#[test]
fn a_ternary_reads_its_condition_and_both_values() {
    let set = statement_set("int f(int c, int a, int b, int y) { y = c ? a : b; return y; }", 0);
    assert_eq!(named(&set.reads), names_of(&["c", "a", "b"]));
    assert_eq!(named(&set.writes), names_of(&["y"]));
}

#[test]
fn a_ternary_argument_hands_the_callee_either_branch() {
    let pointers = statement_set("int f(int c, int *p, int *q) { g(c ? p : q); return 0; }", 0);
    let integers = statement_set("int f(int c) { g(c ? 1 : 2); return 0; }", 0);
    assert!(pointers.writes.is_pointee(), "either branch may be a pointer");
    assert!(!integers.writes.is_pointee() && integers.effect);
}
