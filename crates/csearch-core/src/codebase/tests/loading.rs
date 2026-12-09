use super::*;
use crate::lang::CSubset;

#[test]
fn load_keeps_the_unit_reporting() {
    let cb = code_base("int f(int x) { goto end; return x; } int g(int y) { return y; }");
    assert_eq!((cb.lowered, cb.seen), (1, 2));
    assert_eq!(cb.skipped.len(), 1);
}

#[test]
fn load_adds_the_unit_to_the_egraph() {
    let cb = code_base("int f(void) { return 0; }");
    let nodes = cb
        .egraph
        .enodes_applied(&cb.egraph.find_applied_id(&cb.root));
    let units: Vec<_> = nodes
        .iter()
        .filter_map(|n| match n {
            CSubset::Unit(po) => Some(po.elements.len()),
            _ => None,
        })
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
    let unit = cb
        .egraph
        .enodes_applied(&cb.egraph.find_applied_id(&cb.root));
    let function = unit
        .iter()
        .find_map(|n| match n {
            CSubset::Unit(po) => po.elements.first().cloned(),
            _ => None,
        })
        .unwrap();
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
