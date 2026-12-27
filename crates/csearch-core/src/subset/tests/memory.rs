use super::*;
use crate::subset::memory::{Access, MemoryFacts};

fn id(name: &str) -> Identifier {
    Identifier(name.to_string())
}

fn facts(src: &str) -> MemoryFacts {
    MemoryFacts::of_function(&function_of(src))
}

/// How `operand`, the operand of `return *(operand);`, is addressed, given the declarations `decls`.
fn access_of(decls: &str, operand: &str) -> Access {
    let function = function_of(&format!("int f(void) {{ {decls} return *({operand}); }}"));
    let facts = MemoryFacts::of_function(&function);
    let ExprKind::Deref(inner) = returned(&function).kind else { panic!("expected a deref") };
    facts.access(&inner)
}

fn returned(function: &Function) -> Expression {
    match &function.body.statements.last().expect("a statement").kind {
        StmtKind::Return(Some(e)) => e.clone(),
        other => panic!("expected Return, got {other:?}"),
    }
}

#[test]
fn a_local_array_is_a_region_and_a_base() {
    let f = facts("int f(void) { int a[10]; a[0] = 1; return 0; }");
    assert!(f.is_region(&id("a")));
    assert!(f.bases.contains(&id("a")));
}

#[test]
fn an_array_parameter_is_a_stable_pointer_not_a_region() {
    let f = facts("int f(int a[]) { return a[0]; }");
    assert!(!f.is_region(&id("a")));
    assert!(f.is_stable_pointer(&id("a")));
}

#[test]
fn a_parameter_the_function_never_assigns_is_stable() {
    assert!(facts("void f(int *p) { *p = 1; }").is_stable_pointer(&id("p")));
}

#[test]
fn an_assigned_or_address_taken_parameter_is_not_stable() {
    for src in [
        "void f(int *p) { p = p + 1; *p = 1; }",
        "void f(int *p, int *q) { p = q; }",
        "void f(int *p) { p++; }",
        "void f(int *p) { g(&p); *p = 1; }",
    ] {
        assert!(!facts(src).is_stable_pointer(&id("p")), "{src}");
    }
}

#[test]
fn a_local_pointer_and_an_undeclared_name_are_never_stable() {
    let f = facts("void f(void) { int y; int *p = &y; *p = 1; *g = 2; }");
    assert!(!f.is_stable_pointer(&id("p")) && !f.is_stable_pointer(&id("g")));
}

#[test]
fn a_pointer_parameter_is_a_base_but_not_a_region() {
    let f = facts("int f(int *p) { return *p; }");
    assert!(f.bases.contains(&id("p")));
    assert!(!f.is_region(&id("p")));
}

#[test]
fn assigning_a_pointer_changes_nothing_and_its_target_is_a_cell() {
    let f = facts("int f(void) { int x; int *p; p = &x; *p = 1; return x; }");
    assert!(!f.is_region(&id("p")));
    assert!(f.is_cell(&id("x")));
}

#[test]
fn an_initialiser_with_an_address_makes_the_variable_a_cell() {
    let f = facts("int f(void) { int y; int *p = &y; *p = 1; return y; }");
    assert!(f.is_cell(&id("y")));
    assert!(!f.is_cell(&id("p")));
}

#[test]
fn an_undeclared_base_is_a_base_not_a_region() {
    let f = facts("int f(int i) { return g[i]; }");
    assert!(f.bases.contains(&id("g")));
    assert!(!f.is_region(&id("g")));
}

#[test]
fn an_offset_around_one_region_name_is_precise() {
    let decls = "int a[10]; int i;";
    for operand in ["a + i", "i + a", "a + i * 2", "a - 1"] {
        assert_eq!(access_of(decls, operand), Access::Region(id("a")), "{operand}");
    }
}

#[test]
fn a_stable_pointer_parameter_is_its_own_region() {
    let function = function_of("int f(int *p, int i) { return *(p + i); }");
    let facts = MemoryFacts::of_function(&function);
    let ExprKind::Deref(inner) = returned(&function).kind else { panic!("expected a deref") };
    assert_eq!(facts.access(&inner), Access::Region(id("p")));
}

#[test]
fn two_regions_or_a_pointer_make_a_pointer_access() {
    assert_eq!(access_of("int a[10]; int b[10];", "a + b"), Access::Pointer);
    assert_eq!(access_of("int *p;", "p + 1"), Access::Pointer);
    assert_eq!(access_of("int i;", "i"), Access::Pointer);
}

#[test]
fn the_rank_decides_whether_a_nested_access_stays_in_the_region() {
    assert_eq!(access_of("int m[3][3]; int i; int j;", "*(m + i) + j"), Access::Region(id("m")));
    assert_eq!(access_of("int *a[3]; int i; int j;", "*(a + i) + j"), Access::Pointer);
}

#[test]
fn the_default_facts_treat_everything_as_a_pointer() {
    let function = function_of("int f(void) { int a[10]; return *(a + 1); }");
    let ExprKind::Deref(inner) = returned(&function).kind else { panic!("expected a deref") };
    assert_eq!(MemoryFacts::default().access(&inner), Access::Pointer);
}

#[test]
fn a_negated_offset_does_not_leave_the_region() {
    assert_eq!(access_of("int a[10]; int i;", "a + -i"), Access::Region(id("a")));
}

#[test]
fn an_address_taken_under_a_not_still_makes_a_cell() {
    let f = facts("int f(void) { int x; int *p; return !(&x == p); }");
    assert!(f.cells.contains(&id("x")));
}

#[test]
fn an_address_taken_in_either_branch_of_a_ternary_makes_a_cell() {
    let f = facts("int f(int c) { int x; int y; int *p; p = c ? &x : &y; return 0; }");
    assert!(f.cells.contains(&id("x")) && f.cells.contains(&id("y")));
}
