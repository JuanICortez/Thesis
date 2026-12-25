use super::*;
use crate::lang::CSubset;
use slotted_egraphs::PartialOrder;

/// Lists every `Unit` node in the e-graph.
fn unit_nodes(cb: &CodeBase) -> Vec<PartialOrder> {
    cb.egraph
        .ids()
        .into_iter()
        .flat_map(|id| cb.egraph.enodes(id))
        .filter_map(|n| match n {
            CSubset::Unit(po) => Some(po),
            _ => None,
        })
        .collect()
}

#[test]
fn load_keeps_the_unit_reporting() {
    let cb = code_base("int f(int x) { goto end; return x; } int g(int y) { return y; }");
    assert_eq!((cb.lowered, cb.seen), (1, 2));
    assert_eq!(cb.skipped.len(), 1);
}

#[test]
fn load_adds_the_unit_to_the_egraph() {
    let cb = code_base("int f(void) { return 0; }");
    let units: Vec<_> = unit_nodes(&cb)
        .iter()
        .map(|po| po.elements.len())
        .collect();
    assert_eq!(units, vec![1]);
}

#[test]
fn an_empty_source_loads() {
    assert_eq!(code_base("").lowered, 0);
}

#[test]
fn load_records_a_functions_span() {
    let src = "int f(void) { return 0; }";
    let cb = code_base(src);
    let function = unit_nodes(&cb)[0].elements[0].clone();
    let spans = cb.spans_of(&function);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].slice(src), src);
}

#[test]
fn a_repeated_constant_collects_every_occurrence() {
    let src = "void f(int c, int d) { c = 1; d = 1; }";
    let cb = code_base(src);
    let one = cb.egraph.lookup(&CSubset::Num(1)).unwrap();
    let spans = cb.spans_of(&one);
    assert_eq!(spans.len(), 2);
    assert!(spans.iter().all(|s| s.slice(src) == "1"));
    assert!(spans[0] < spans[1]);
}

#[test]
fn a_constant_sum_is_folded_before_loading() {
    let cb = code_base(SUM_AND_TWO);
    assert!(cb.search_expr("(add ?a ?b)").unwrap().is_empty());
    let matches = cb.search_expr("2").unwrap();
    assert_eq!(matches.len(), 1);
    assert!(matches[0].spans.contains(&span_of(SUM_AND_TWO, "1 + 1")));
    assert!(matches[0].spans.contains(&span_of(SUM_AND_TWO, "2")));
}

fn skipped_kinds(src: &str) -> Vec<String> {
    code_base(src).skipped.iter().map(|s| s.error.kind.clone()).collect()
}

#[test]
fn array_and_pointer_declarations_and_parameters_load() {
    for src in [
        "void f(void) { int a[10]; a[0] = 1; }",
        "void f(void) { int a[10][10]; a[1][2] = 1; }",
        "void f(void) { int *p; }",
        "void f(int y) { int *p = &y; *p = 1; }",
        "void f(void) { int *p, q; q = 1; }",
        "void f(int *p) { *p = 1; }",
        "void f(int a[]) { a[0] = 1; }",
        "void f(int a[10][10]) { a[1][2] = 1; }",
        "void f(int **pp) { **pp = 1; }",
    ] {
        assert!(skipped_kinds(src).is_empty(), "{src}: {:?}", skipped_kinds(src));
    }
}

#[test]
fn a_variable_length_array_and_an_initialiser_list_are_named_errors() {
    for src in ["void f(int n) { int a[n]; }", "void f(void) { int a[3] = {1, 2, 3}; }"] {
        let kinds = skipped_kinds(src);
        assert_eq!(kinds.len(), 1, "{src}: {kinds:?}");
        assert!(!kinds[0].is_empty(), "{src}");
    }
}

#[test]
fn an_increment_or_a_call_inside_an_index_or_target_is_a_named_error() {
    for src in [
        "void f(int *a, int i) { a[i++] = 1; }",
        "void f(int *p) { *p++ = 1; }",
        "void f(int *a) { a[g()] += 1; }",
    ] {
        let kinds = skipped_kinds(src);
        assert_eq!(kinds.len(), 1, "{src}: {kinds:?}");
        assert!(!kinds[0].is_empty(), "{src}");
    }
}

#[test]
fn a_function_with_memory_is_loaded_and_its_statements_are_searchable() {
    let cb = code_base("void f(int *p, int a[], int x) { *p = 1; scanf(\"%d\", &x); a[2] = x; }");
    assert!(cb.skipped.is_empty());
    let found = cb.search_statements(&["...", "(assign (deref ?q) 1)", "..."]).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn compound_assignment_and_increment_on_memory_load() {
    for src in [
        "void f(int *a, int i) { a[i] += 1; }",
        "void f(int *p) { *p += 1; }",
        "void f(int a[3][3], int i, int j) { a[i][j] -= 2; }",
        "void f(int *a, int i) { a[i]++; }",
        "void f(int *p) { (*p)--; }",
        "void f(int *p) { ++*p; }",
    ] {
        assert!(skipped_kinds(src).is_empty(), "{src}: {:?}", skipped_kinds(src));
    }
}
