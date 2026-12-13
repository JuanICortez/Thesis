use super::*;
use crate::subset::lower_function_named;

fn named(src: &str) -> (Lowered, Vec<(Slot, Identifier)>) {
    lower_function_named(&function_of(src)).expect("lowers")
}

fn names(src: &str) -> Vec<String> {
    named(src).1.into_iter().map(|(_, name)| name.0).collect()
}

#[test]
fn a_function_reports_each_name_once_in_first_use_order() {
    assert_eq!(names("int f(int a, int b) { return a + b + a; }"), ["a", "b"]);
}

#[test]
fn a_name_used_only_in_the_body_is_reported() {
    assert_eq!(names("int f() { return x + y; }"), ["x", "y"]);
}

#[test]
fn the_reported_slots_are_the_ones_bound_by_the_body() {
    let (lowered, binders) = named("int f(int a) { int b; b = a; return b; }");
    let bound = &multi_bind(body(&lowered.0)).slots;
    let reported: Vec<Slot> = binders.iter().map(|(slot, _)| *slot).collect();
    assert_eq!(&reported, bound);
}
