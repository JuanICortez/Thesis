//! The storage kind each declarator gives a name.

use super::{first_function, lower};
use crate::cast::*;

fn kinds(source: &str, names: &[&str]) -> Vec<Option<Storage>> {
    let unit = lower(source);
    let function = first_function(&unit);
    names
        .iter()
        .map(|name| function.storage.get(&Identifier(name.to_string())).copied())
        .collect()
}

#[test]
fn parameters_record_scalar_pointer_and_array_ranks() {
    let source = "int f(int n, int *p, int a[], int m[3][3], int **pp) { return 0; }";
    assert_eq!(
        kinds(source, &["n", "p", "a", "m", "pp"]),
        [
            Some(Storage::Scalar),
            Some(Storage::Pointer),
            Some(Storage::Pointer),
            Some(Storage::Pointer),
            Some(Storage::Pointer),
        ]
    );
}

#[test]
fn local_declarations_record_their_kind() {
    let source = "void f(void) { int x; int b[10]; int *q = &x; int u, *v; int *w[3]; int (*r)[3]; }";
    assert_eq!(
        kinds(source, &["x", "b", "q", "u", "v", "w", "r"]),
        [
            Some(Storage::Scalar),
            Some(Storage::Array(1)),
            Some(Storage::Pointer),
            Some(Storage::Scalar),
            Some(Storage::Pointer),
            Some(Storage::PointerArray(1)),
            Some(Storage::Pointer),
        ]
    );
}

#[test]
fn declarations_in_nested_blocks_and_for_loops_are_recorded() {
    let source = "void f(int n) { if (n) { int t; } for (int i = 0; i < n; i = i + 1) { int *s; } }";
    assert_eq!(
        kinds(source, &["t", "i", "s"]),
        [Some(Storage::Scalar), Some(Storage::Scalar), Some(Storage::Pointer)]
    );
}

#[test]
fn a_name_declared_with_two_kinds_is_a_pointer() {
    let source = "void f(int n) { if (n) { int x; } else { int *x; } }";
    assert_eq!(kinds(source, &["x"]), [Some(Storage::Pointer)]);
}

#[test]
fn a_type_that_is_not_a_builtin_is_a_pointer() {
    let source = "void f(my_t t, unsigned long u, const char c) { struct s v; }";
    assert_eq!(
        kinds(source, &["t", "u", "c", "v"]),
        [
            Some(Storage::Pointer),
            Some(Storage::Scalar),
            Some(Storage::Scalar),
            Some(Storage::Pointer)
        ]
    );
}

#[test]
fn an_undeclared_name_and_the_function_itself_are_absent() {
    let source = "void f(void) { g = 1; }";
    assert_eq!(kinds(source, &["g", "f"]), [None, None]);
    assert!(first_function(&lower("int f(void) { return 0; }")).storage.is_empty());
}

#[test]
fn an_array_whose_elements_are_pointers_is_its_own_kind() {
    let source = "void f(void) { int *a[3]; int m[2][2]; int *n[2][2]; char *v[4]; }";
    assert_eq!(
        kinds(source, &["a", "m", "n", "v"]),
        [
            Some(Storage::PointerArray(1)),
            Some(Storage::Array(2)),
            Some(Storage::PointerArray(2)),
            Some(Storage::PointerArray(1)),
        ]
    );
}

#[test]
fn an_array_parameter_is_a_pointer_as_in_c() {
    let source = "void f(int a[], int m[3][3], int *c[3]) { }";
    assert_eq!(
        kinds(source, &["a", "m", "c"]),
        [Some(Storage::Pointer), Some(Storage::Pointer), Some(Storage::Pointer)]
    );
}
