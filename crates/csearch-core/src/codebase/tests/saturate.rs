use std::time::Duration;

use slotted_egraphs::StopReason;

use super::*;
use crate::codebase::{SaturateError, SaturationLimits};
use crate::rewrite::{RuleSpec, When};

fn with_rules(src: &str, rules: &[RuleSpec]) -> CodeBase {
    let mut cb = code_base(src);
    cb.add_rules(rules).unwrap();
    cb
}

fn count(cb: &CodeBase, pattern: &str) -> usize {
    cb.search_expr(pattern).unwrap().len()
}

fn mul_two() -> RuleSpec {
    RuleSpec::new("mul-two", "(mul ?a 2)", "(add ?a ?a)")
}

fn conditional(name: &str, lhs: &str, rhs: &str, condition: &str, arg: &str) -> RuleSpec {
    let mut spec = RuleSpec::new(name, lhs, rhs);
    spec.when = Some(When {
        condition: condition.to_string(),
        args: vec![arg.to_string()],
    });
    spec
}

fn grow() -> RuleSpec {
    RuleSpec::new("grow", "(add ?a ?b)", "(add ?a (add ?b 0))")
}

#[test]
fn mul_two_makes_an_add_match() {
    let src = "int f(int x) { return x * 2; }";
    let mut cb = with_rules(src, &[mul_two()]);
    assert_eq!(count(&cb, "(add ?a ?a)"), 0);
    cb.saturate(&SaturationLimits::default()).unwrap();
    let matches = cb.search_expr("(add ?a ?a)").unwrap();
    assert_eq!(matches.len(), 1);
    assert!(
        matches[0].spans.contains(&span_of(src, "x * 2")),
        "{:?}",
        matches[0].spans
    );
}

#[test]
fn an_explicit_pat_tag_fires_like_no_tag() {
    let mut spec = mul_two();
    spec.lhs_tag = Some("pat".to_string());
    spec.rhs_tag = Some("pat".to_string());
    let mut cb = with_rules("int f(int x) { return x * 2; }", &[spec]);
    cb.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&cb, "(add ?a ?a)"), 1);
}

#[test]
fn a_rule_can_end_in_a_bare_number() {
    let src = "int f(int x) { return x * 0; }";
    let mut cb = with_rules(src, &[RuleSpec::new("mul-zero", "(mul ?a 0)", "0")]);
    cb.saturate(&SaturationLimits::default()).unwrap();
    let matches = cb.search_expr("0").unwrap();
    assert!(
        matches
            .iter()
            .any(|m| m.spans.contains(&span_of(src, "x * 0"))),
        "{matches:?}"
    );
}

#[test]
fn gt_lt_flips_a_comparison() {
    let mut cb = with_rules(
        "int f(int a, int b) { return a > b; }",
        &[RuleSpec::new("gt-lt", "(gt ?a ?b)", "(lt ?b ?a)")],
    );
    cb.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&cb, "(lt ?x ?y)"), 1);
}

#[test]
fn const_condition_gates_the_rule() {
    let rule = || conditional("swap", "(mul ?a ?b)", "(add ?b ?a)", "const", "b");
    let mut constant = with_rules("int f(int x) { return x * 2; }", &[rule()]);
    constant.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&constant, "(add ?p ?q)"), 1);

    let mut variable = with_rules("int f(int x, int y) { return x * y; }", &[rule()]);
    variable.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&variable, "(add ?p ?q)"), 0);
}

#[test]
fn nonzero_condition_gates_the_rule() {
    let rule = || {
        conditional(
            "cancel",
            "(div (mul ?a ?b) ?b)",
            "(add ?a 0)",
            "nonzero",
            "b",
        )
    };
    let mut two = with_rules("int f(int x) { return (x * 2) / 2; }", &[rule()]);
    two.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&two, "(add ?p 0)"), 1);

    let mut zero = with_rules("int f(int x) { return (x * 0) / 0; }", &[rule()]);
    zero.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&zero, "(add ?p 0)"), 0);
}

#[test]
fn saturate_without_rules_stops_saturated() {
    let mut cb = code_base(ADD);
    let report = cb.saturate(&SaturationLimits::default()).unwrap();
    assert!(
        matches!(report.stop_reason, StopReason::Saturated),
        "{report:?}"
    );
}

#[test]
fn saturate_can_run_twice() {
    let mut cb = with_rules("int f(int x) { return x * 2; }", &[mul_two()]);
    let first = cb.saturate(&SaturationLimits::default()).unwrap();
    let second = cb.saturate(&SaturationLimits::default()).unwrap();
    assert!(
        matches!(second.stop_reason, StopReason::Saturated),
        "{second:?}"
    );
    assert_eq!(first.egraph_nodes, second.egraph_nodes);
}

#[test]
fn a_growing_rule_stops_at_the_node_limit() {
    let mut cb = with_rules("int f(int a, int b) { return a + b; }", &[grow()]);
    let limits = SaturationLimits {
        node_limit: 200,
        iter_limit: 10_000,
        ..SaturationLimits::default()
    };
    let report = cb.saturate(&limits).unwrap();
    assert!(
        matches!(report.stop_reason, StopReason::NodeLimit),
        "{report:?}"
    );
    assert!(count(&cb, "(add ?a ?b)") > 0);
}

#[test]
fn an_iteration_limit_is_reported() {
    let mut cb = with_rules("int f(int a, int b) { return a + b; }", &[grow()]);
    let limits = SaturationLimits {
        iter_limit: 2,
        node_limit: 1_000_000,
        time_limit: Duration::from_secs(60),
    };
    let report = cb.saturate(&limits).unwrap();
    assert!(
        matches!(report.stop_reason, StopReason::IterationLimit),
        "{report:?}"
    );
}

#[test]
fn a_rule_list_and_a_rule_file_give_the_same_graph() {
    let src = "int f(int x, int a, int b) { int c; c = x * 2; return a > b; }";
    let rules = vec![
        mul_two(),
        RuleSpec::new("gt-lt", "(gt ?a ?b)", "(lt ?b ?a)"),
    ];
    let mut from_list = with_rules(src, &rules);
    let mut from_file = code_base(src);
    let json = r#"[
        {"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"},
        {"name": "gt-lt", "lhs": "(gt ?a ?b)", "rhs": "(lt ?b ?a)"}
    ]"#;
    std::fs::create_dir_all(".tmp").unwrap();
    std::fs::write(".tmp/same-graph.json", json).unwrap();
    from_file
        .add_rules_file(std::path::Path::new(".tmp/same-graph.json"))
        .unwrap();

    let a = from_list.saturate(&SaturationLimits::default()).unwrap();
    let b = from_file.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(
        (a.egraph_nodes, a.egraph_classes),
        (b.egraph_nodes, b.egraph_classes)
    );
    for pattern in ["(add ?a ?a)", "(lt ?x ?y)", "(mul ?a 2)"] {
        assert_eq!(
            count(&from_list, pattern),
            count(&from_file, pattern),
            "{pattern}"
        );
    }
}

#[test]
fn an_unsound_rule_is_an_error_not_a_panic() {
    let mut cb = with_rules(
        "int f() { return 1; }",
        &[RuleSpec::new("bad", "1", "2")],
    );
    let error = cb.saturate(&SaturationLimits::default()).unwrap_err();
    assert!(matches!(error, SaturateError::UnsoundRule(_)), "{error:?}");
    assert!(matches!(cb.search_expr("1"), Err(SearchError::Unusable)));
    assert_eq!(
        cb.saturate(&SaturationLimits::default()).unwrap_err(),
        SaturateError::Unusable
    );
}

#[test]
fn mod_idempotence_is_gated_on_a_nonzero_divisor() {
    let rule = || {
        conditional(
            "mod-idem",
            "(mod (mod ?a ?b) ?b)",
            "(mod ?a ?b)",
            "nonzero",
            "b",
        )
    };

    let mut three = with_rules("int f(int x) { return (x % 3) % 3; }", &[rule()]);
    three.saturate(&SaturationLimits::default()).unwrap();
    // fires: the rewritten form lands in the same class as the original
    assert_eq!(count(&three, "(mod ?p 3)"), 2);
}

#[test]
fn a_divisor_written_as_arithmetic_is_nonzero_after_folding() {
    let rule = conditional(
        "mod-idem",
        "(mod (mod ?a ?b) ?b)",
        "(mod ?a ?b)",
        "nonzero",
        "b",
    );
    let mut cb = with_rules("int f(int x) { return (x % (3 - 1)) % (3 - 1); }", &[rule]);
    cb.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&cb, "(mod ?p 2)"), 2);
}

fn memory_rules() -> Vec<RuleSpec> {
    crate::rewrite::parse_rules_json(include_str!("../../../../../examples/rules-memory.json")).unwrap()
}

#[test]
fn the_memory_example_file_holds_the_two_identity_rules() {
    assert_eq!(
        memory_rules(),
        [
            RuleSpec::new("deref-addr", "(deref (addr ?a))", "?a"),
            RuleSpec::new("addr-deref", "(addr (deref ?a))", "?a"),
        ]
    );
}

#[test]
fn deref_of_an_address_saturates_to_the_variable() {
    let src = "int f(int x) { int *p = &x; return *(&x) + 1; }";
    let mut cb = with_rules(src, &memory_rules());
    assert_eq!(count(&cb, "(deref (addr ?a))"), 1);
    assert_eq!(count(&cb, "(add (var $x) 1)"), 0);
    cb.saturate(&SaturationLimits::default()).unwrap();
    assert_eq!(count(&cb, "(add (var $x) 1)"), 1);
}
