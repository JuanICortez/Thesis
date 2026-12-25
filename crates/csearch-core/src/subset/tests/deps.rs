use super::*;

fn edges(src: &str) -> Vec<(usize, usize)> {
    let unit = build_translation_unit(src);
    let function = unit.functions().next().expect("a function");
    let declared = function.params.iter().cloned().collect();
    order_of(&function.body.statements, &declared, &MemoryFacts::of_function(function))
        .edges
        .into_iter()
        .collect()
}

#[test]
fn raw_and_war_without_a_redundant_waw() {
    assert_eq!(
        edges("int f(int x, int y) { x = 1; y = x; x = 2; return y; }"),
        vec![(0, 1), (1, 2), (1, 3)]
    );
}

#[test]
fn waw_when_no_read_sits_between() {
    assert_eq!(
        edges("int f(int x) { x = 1; x = 2; return 0; }"),
        vec![(0, 1)]
    );
}

#[test]
fn a_read_with_no_def_gives_no_edge() {
    assert_eq!(edges("int f(int x) { return x; }"), vec![]);
}

#[test]
fn two_calls_are_ordered() {
    assert_eq!(
        edges("int f(int a) { g(a); h(a); return 0; }"),
        vec![(0, 1), (1, 2)]
    );
}

#[test]
fn an_unrelated_write_is_not_ordered_against_a_call() {
    assert_eq!(
        edges("int f(int a, int b) { g(a); b = 1; return b; }"),
        vec![(0, 2), (1, 2)]
    );
}

#[test]
fn a_compound_depends_on_the_earlier_def_of_what_it_may_write() {
    assert_eq!(
        edges("int f(int c) { int x = 3; if (c) { x = 5; } return x; }"),
        vec![(0, 1), (1, 2)]
    );
}

#[test]
fn unsupported_is_ordered_against_everything_declared() {
    assert_eq!(
        edges("int f(int a) { int x = 1; goto end; x = 2; return 0; }"),
        vec![(0, 1), (1, 2), (1, 3)]
    );
}

#[test]
fn a_return_is_ordered_after_a_call() {
    assert_eq!(edges("int f(int a) { g(a); return a; }"), vec![(0, 1)]);
}

#[test]
fn an_empty_body_has_no_edges() {
    assert_eq!(edges("int f(void) { }"), vec![]);
}

#[test]
fn a_statement_never_depends_on_itself() {
    let found = edges("int f(int x) { x = x + 1; x = x + 1; return 0; }");
    assert!(found.contains(&(0, 1)), "{found:?}");
    assert!(found.iter().all(|(i, j)| i < j), "{found:?}");
}

#[test]
fn two_readers_both_precede_the_next_write() {
    let found = edges("int f(int x, int a, int b) { a = x; b = x; x = 0; return 0; }");
    assert!(
        found.contains(&(0, 2)) && found.contains(&(1, 2)),
        "{found:?}"
    );
}

#[test]
fn a_redeclared_name_is_the_same_name() {
    let found = edges("int f(void) { int x = 1; int x = 2; return 0; }");
    assert!(found.contains(&(0, 1)), "{found:?}");
}

#[test]
fn unsupported_first_with_nothing_declared() {
    assert_eq!(
        edges("int f(void) { goto end; g(); return 0; }"),
        vec![(0, 1), (1, 2)]
    );
}

fn dependencies(src: &str) -> Dependencies {
    let unit = build_translation_unit(src);
    let function = unit.functions().next().expect("a function");
    dependencies_of(function)
}

fn edges_of(order: &Order) -> Vec<(usize, usize)> {
    order.edges.iter().copied().collect()
}

#[test]
fn children_mirror_the_nesting() {
    let deps = dependencies(
        "int f(int c) { if (c) { c = 1; } else { c = 2; } while (c) { c = c - 1; } return c; }",
    );
    assert_eq!(deps.children.len(), 3);
    assert_eq!(deps.children[0].len(), 2);
    assert_eq!(deps.children[1].len(), 1);
    assert_eq!(deps.children[2].len(), 0);
}

#[test]
fn a_body_read_with_no_earlier_body_write_has_no_inner_edge() {
    let deps = dependencies("int f(int n, int s) { while (n) { s = s + n; } return s; }");
    assert_eq!(edges_of(&deps.children[0][0].order), vec![]);
    assert_eq!(edges_of(&deps.order), vec![(0, 1)]);
}

#[test]
fn inner_edges_use_the_bodys_own_indices() {
    let deps =
        dependencies("int f(int x, int y, int c) { if (c) { x = 1; y = x; x = 2; } return y; }");
    assert_eq!(edges_of(&deps.children[0][0].order), vec![(0, 1), (1, 2)]);
}

#[test]
fn declared_names_reach_a_nested_unsupported() {
    let deps = dependencies("int f(int c) { int x = 1; if (c) { goto end; x = 2; } return x; }");
    assert_eq!(edges_of(&deps.children[1][0].order), vec![(0, 1)]);
}

#[test]
fn an_empty_function_has_an_empty_tree() {
    let deps = dependencies("int f(void) { }");
    assert_eq!(deps.order.len, 0);
    assert!(deps.children.is_empty());
}

/// `y` is never declared (a global), so only the summary's explicit names
/// can make the `if` read it; they must survive an unbounded set.
#[test]
fn explicit_names_survive_an_unbounded_set() {
    assert_eq!(
        edges("int f(int c) { if (c) { goto end; t = y; } y = 1; return 0; }"),
        vec![(0, 1), (0, 2)]
    );
}

/// The body edges of the first function after the source rewrite, so `a[i]` is already `*(a + i)`.
fn memory_edges(src: &str) -> Vec<(usize, usize)> {
    dependencies_of(&function_of(src)).order.edges.into_iter().collect()
}

#[test]
fn two_arrays_commute_and_the_read_waits_for_both() {
    let edges = memory_edges(
        "void f(int a[], int b[], int x, int y) { scanf(\"%d\", &x); a[0] = x; b[0] = 5; y = a[0] + b[0]; }",
    );
    assert_eq!(edges, vec![(0, 1), (1, 3), (2, 3)]);
}

#[test]
fn a_store_through_a_pointer_orders_against_the_cell_it_was_initialised_from() {
    let edges = memory_edges("void f(int y, int z) { int *p = &y; *p = 1; z = y; }");
    assert!(edges.contains(&(1, 2)), "{edges:?}");
}

#[test]
fn a_plain_local_is_untouched_by_a_pointer_store() {
    let edges = memory_edges("void f(int *p, int u, int w) { u = 5; *p = 1; w = u; }");
    assert_eq!(edges, vec![(0, 2)]);
}

#[test]
fn two_pointer_parameters_are_taken_not_to_alias() {
    assert_eq!(memory_edges("void f(int *q, int *r, int y) { *q = 1; y = *r; }"), vec![]);
}

#[test]
fn accesses_through_the_same_pointer_parameter_stay_ordered() {
    let edges = memory_edges("void f(int *p, int y) { *p = 1; y = *p; }");
    assert!(edges.contains(&(0, 1)), "{edges:?}");
}

#[test]
fn an_assigned_pointer_may_alias_a_pointer_parameter() {
    let edges = memory_edges("void f(int *q, int *w, int y) { w = q; *q = 1; y = *w; }");
    assert!(edges.contains(&(1, 2)), "{edges:?}");
}

#[test]
fn a_store_and_a_load_through_an_undeclared_name_stay_ordered() {
    let edges = memory_edges("void f(int *p, int y) { *p = 1; y = g[0]; }");
    assert!(edges.contains(&(0, 1)), "{edges:?}");
}

#[test]
fn a_call_given_a_pointer_parameter_leaves_another_parameters_memory_alone() {
    assert_eq!(memory_edges("void f(int *q, int *p) { g(q); *p = 1; }"), vec![]);
}

#[test]
fn a_call_given_a_pointer_orders_against_a_store_through_an_assigned_pointer() {
    let edges = memory_edges("void f(int *q, int *p) { p = q; g(q); *p = 1; }");
    assert!(edges.contains(&(1, 2)), "{edges:?}");
}

#[test]
fn a_call_given_a_scalar_or_a_constant_leaves_stores_alone() {
    assert_eq!(memory_edges("void f(int n, int *p) { g(n); *p = 1; }"), vec![]);
    assert_eq!(memory_edges("void f(int a[]) { g(1); a[0] = 2; }"), vec![]);
}

#[test]
fn a_call_given_an_array_of_pointers_orders_against_what_the_pointers_reach() {
    let edges = memory_edges("void f(void) { int *q[3]; int y; q[0] = &y; g(q); y = 3; }");
    assert!(edges.contains(&(3, 4)), "{edges:?}");
}

#[test]
fn a_call_given_an_array_of_integers_still_touches_only_that_array() {
    let edges = memory_edges("void f(int *p) { int q[3]; int y; g(q); y = 3; }");
    assert!(!edges.contains(&(2, 3)), "{edges:?}");
}
