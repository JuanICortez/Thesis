use super::*;

fn format_error(text: &str) -> RuleError {
    let error = parse_rules_json(text).unwrap_err();
    assert!(matches!(error.kind, RuleErrorKind::Format(_)), "{error}");
    assert_eq!(error.rule, None);
    error
}

#[test]
fn a_minimal_rule_parses_from_json() {
    let specs =
        parse_rules_json(r#"[{"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}]"#)
            .unwrap();
    assert_eq!(
        specs,
        vec![RuleSpec::new("mul-two", "(mul ?a 2)", "(add ?a ?a)")]
    );
}

#[test]
fn tags_and_a_condition_parse() {
    let text = r#"[{"name": "r", "lhs": "(div ?a ?a)", "rhs": "1",
            "lhs_tag": "pat", "rhs_tag": "pat",
            "when": {"condition": "nonzero", "args": ["a"]}}]"#;
    let spec = &parse_rules_json(text).unwrap()[0];
    assert_eq!(spec.lhs_tag.as_deref(), Some("pat"));
    assert_eq!(spec.rhs_tag.as_deref(), Some("pat"));
    let when = spec.when.as_ref().unwrap();
    assert_eq!(
        (when.condition.as_str(), when.args.as_slice()),
        ("nonzero", &["a".to_string()][..])
    );
}

#[test]
fn an_empty_array_is_zero_rules() {
    assert!(parse_rules_json("[]").unwrap().is_empty());
}

#[test]
fn an_unknown_field_is_a_format_error() {
    format_error(r#"[{"name": "r", "lhs": "(add ?a ?b)", "rhs": "?a", "lhs_tags": "pat"}]"#);
}

#[test]
fn a_missing_field_is_a_format_error() {
    format_error(r#"[{"name": "r", "lhs": "(add ?a ?b)"}]"#);
}

#[test]
fn malformed_json_is_a_format_error() {
    format_error(r#"[{"name": "r""#);
}

#[test]
fn a_non_array_is_a_format_error() {
    format_error(r#"{"name": "r", "lhs": "(add ?a ?b)", "rhs": "?a"}"#);
}

#[test]
fn an_array_side_parses_as_statements() {
    let text = r#"[{"name": "r",
            "lhs": ["...", "(if ?c ?t ?e)", "..."],
            "rhs": ["...", "?e*", "..."]}]"#;
    assert_eq!(
        parse_rules_json(text).unwrap(),
        vec![RuleSpec::statements(
            "r",
            &["...", "(if ?c ?t ?e)", "..."],
            &["...", "?e*", "..."]
        )]
    );
}

#[test]
fn a_string_side_still_parses_as_a_pattern() {
    let text = r#"[{"name": "r", "lhs": "(add ?a 0)", "rhs": "?a"}]"#;
    assert_eq!(
        parse_rules_json(text).unwrap(),
        vec![RuleSpec::new("r", "(add ?a 0)", "?a")]
    );
}

#[test]
fn a_side_that_is_neither_is_a_format_error() {
    format_error(r#"[{"name": "r", "lhs": 5, "rhs": "?a"}]"#);
}
