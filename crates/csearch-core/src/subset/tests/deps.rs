use super::*;

fn edges(src: &str) -> Vec<(usize, usize)> {
    let unit = build_translation_unit(src);
    let function = unit.functions().next().expect("a function");
    let declared = function.params.iter().cloned().collect();
    order_of(&function.body.statements, &declared)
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
