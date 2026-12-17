use super::*;

fn rule(lhs: &str, rhs: &str) -> RuleSpec {
    RuleSpec::new("r", lhs, rhs)
}

fn when(mut spec: RuleSpec, condition: &str, args: &[&str]) -> RuleSpec {
    spec.when = Some(When {
        condition: condition.to_string(),
        args: args.iter().map(|a| a.to_string()).collect(),
    });
    spec
}

fn error_of(spec: RuleSpec) -> RuleError {
    match compile_rule(&spec) {
        Ok(_) => panic!("expected {spec:?} to be rejected"),
        Err(error) => error,
    }
}

fn named_r(spec: RuleSpec) -> RuleError {
    let error = error_of(spec);
    assert_eq!(error.rule.as_deref(), Some("r"), "{error}");
    error
}

#[test]
fn a_good_rule_compiles() {
    assert!(compile_rule(&rule("(mul ?a 2)", "(add ?a ?a)")).is_ok());
    assert!(compile_rule(&rule("(mul ?a 0)", "0")).is_ok());
    assert!(compile_rule(&when(rule("(add ?a ?b)", "?a"), "const", &["b"])).is_ok());
}

#[test]
fn an_explicit_pat_tag_compiles_like_no_tag() {
    for tag in ["pat", "@pat"] {
        let mut spec = rule("(mul ?a 2)", "(add ?a ?a)");
        spec.lhs_tag = Some(tag.to_string());
        spec.rhs_tag = Some(tag.to_string());
        assert!(compile_rule(&spec).is_ok(), "{tag}");
    }
}

#[test]
fn an_unknown_tag_lists_the_known_ones() {
    let mut spec = rule("(mul ?a 2)", "(add ?a ?a)");
    spec.lhs_tag = Some("multi".to_string());
    assert_eq!(
        named_r(spec).kind,
        RuleErrorKind::UnknownTag {
            side: Side::Lhs,
            tag: "multi".into(),
            known: vec!["pat"]
        }
    );
    let mut spec = rule("(mul ?a 2)", "(add ?a ?a)");
    spec.rhs_tag = Some("seq".to_string());
    let error = named_r(spec);
    assert!(
        matches!(
            error.kind,
            RuleErrorKind::UnknownTag {
                side: Side::Rhs,
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn an_empty_name_is_a_format_error() {
    let error = error_of(RuleSpec::new("  ", "(mul ?a 2)", "?a"));
    assert!(matches!(error.kind, RuleErrorKind::Format(_)), "{error}");
}

#[test]
fn a_bad_pattern_names_the_side() {
    match named_r(rule("(frobnicate ?a)", "?a")).kind {
        RuleErrorKind::Pattern {
            side: Side::Lhs,
            detail,
        } => {
            assert!(detail.contains("frobnicate"), "{detail}")
        }
        other => panic!("{other:?}"),
    }
    let error = named_r(rule("(mul ?a 2)", "(frobnicate ?a)"));
    assert!(
        matches!(
            error.kind,
            RuleErrorKind::Pattern {
                side: Side::Rhs,
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_rhs_variable_missing_from_the_lhs_is_unbound() {
    let error = named_r(rule("(add ?a ?b)", "(add ?a ?c)"));
    assert_eq!(error.kind, RuleErrorKind::UnboundVariable("c".into()));
}

#[test]
fn a_condition_variable_missing_from_the_lhs_is_unbound() {
    let error = named_r(when(rule("(add ?a ?b)", "?a"), "const", &["z"]));
    assert_eq!(error.kind, RuleErrorKind::UnboundVariable("z".into()));
}

#[test]
fn a_condition_argument_may_carry_its_question_mark() {
    assert!(compile_rule(&when(rule("(add ?a ?b)", "?a"), "const", &["?b"])).is_ok());
}

#[test]
fn an_unknown_condition_is_rejected() {
    let error = named_r(when(rule("(add ?a ?b)", "?a"), "frobnicate", &["a"]));
    assert_eq!(
        error.kind,
        RuleErrorKind::UnknownCondition("frobnicate".into())
    );
}

#[test]
fn a_condition_with_the_wrong_arity_is_rejected() {
    let error = named_r(when(rule("(add ?a ?b)", "?a"), "nonzero", &["a", "b"]));
    assert!(
        matches!(error.kind, RuleErrorKind::ConditionArity { found: 2, .. }),
        "{error}"
    );
}

#[test]
fn a_bare_variable_lhs_is_a_shape_error() {
    let error = named_r(rule("?a", "1"));
    assert!(matches!(error.kind, RuleErrorKind::Shape(_)), "{error}");
}

#[test]
fn too_few_children_is_a_pattern_error() {
    for (lhs, rhs) in [("(add ?a)", "?a"), ("(add ?a ?b)", "(add ?a)")] {
        let error = named_r(rule(lhs, rhs));
        assert!(
            matches!(error.kind, RuleErrorKind::Pattern { .. }),
            "{lhs} {rhs}: {error}"
        );
    }
}

#[test]
fn too_many_children_is_a_shape_error() {
    for (lhs, rhs) in [("(add ?a ?b ?c)", "?a"), ("(add ?a ?b)", "(add ?a ?b ?a)")] {
        let error = named_r(rule(lhs, rhs));
        assert!(
            matches!(error.kind, RuleErrorKind::Shape(_)),
            "{lhs} {rhs}: {error}"
        );
    }
}

#[test]
fn a_slot_only_in_the_rhs_is_a_shape_error() {
    let error = named_r(rule("(var $x)", "(var $y)"));
    assert!(matches!(error.kind, RuleErrorKind::Shape(_)), "{error}");
    assert!(compile_rule(&rule("(var $x)", "(var $x)")).is_ok());
}

#[test]
fn a_substitution_in_a_side_is_a_shape_error() {
    for (lhs, rhs) in [
        ("(add ?a[?a := ?b] ?b)", "?a"),
        ("(add ?a ?b)", "(add ?a[?a := ?b] ?b)"),
        ("(add ?a ?b)", "?a[?a := ?b]"),
    ] {
        let error = named_r(rule(lhs, rhs));
        assert!(
            matches!(error.kind, RuleErrorKind::Shape(_)),
            "{lhs} {rhs}: {error}"
        );
    }
}

#[test]
fn a_rule_over_body_compiles() {
    let spec = rule(
        "(if ?c (body (if ?d ?t (body))) (body))",
        "(if (and ?c ?d) ?t (body))",
    );
    assert!(compile_rule(&spec).is_ok());
}

#[test]
fn a_rule_side_with_an_ellipsis_is_a_pattern_error() {
    let error = named_r(rule("(if ?c (body ... ?a ...) ?e)", "?e"));
    assert!(matches!(error.kind, RuleErrorKind::Pattern { .. }), "{error}");
}
