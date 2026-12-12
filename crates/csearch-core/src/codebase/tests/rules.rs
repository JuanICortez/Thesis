use super::*;
use crate::rewrite::{RuleErrorKind, RuleSpec};

fn swap() -> RuleSpec {
    RuleSpec::new("swap", "(add ?x ?y)", "(add ?y ?x)")
}

fn mul_two() -> RuleSpec {
    RuleSpec::new("mul-two", "(mul ?a 2)", "(add ?a ?a)")
}

fn unbound() -> RuleSpec {
    RuleSpec::new("unbound", "(add ?x ?y)", "(add ?x ?z)")
}

fn base() -> CodeBase {
    code_base(ADD)
}

fn temp_rule_file(name: &str, text: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(".tmp").unwrap();
    let path = std::path::PathBuf::from(format!(".tmp/{name}.json"));
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn rules_add_up_across_calls() {
    let mut cb = base();
    cb.add_rules(&[swap()]).unwrap();
    assert_eq!(cb.rule_count(), 1);
    cb.add_rules(&[mul_two()]).unwrap();
    assert_eq!(cb.rule_count(), 2);
}

#[test]
fn one_bad_rule_adds_none() {
    let mut cb = base();
    let error = cb.add_rules(&[swap(), unbound()]).unwrap_err();
    assert_eq!(error.kind, RuleErrorKind::UnboundVariable("z".into()));
    assert_eq!(error.rule.as_deref(), Some("unbound"));
    assert_eq!(cb.rule_count(), 0);
}

#[test]
fn a_duplicate_name_across_calls_is_rejected() {
    let mut cb = base();
    cb.add_rules(&[swap()]).unwrap();
    let error = cb.add_rules(&[swap()]).unwrap_err();
    assert_eq!(error.kind, RuleErrorKind::Duplicate);
    assert_eq!(error.rule.as_deref(), Some("swap"));
    assert_eq!(cb.rule_count(), 1);
}

#[test]
fn a_duplicate_name_inside_one_list_is_rejected() {
    let mut cb = base();
    let error = cb.add_rules(&[swap(), swap()]).unwrap_err();
    assert_eq!(error.kind, RuleErrorKind::Duplicate);
    assert_eq!(cb.rule_count(), 0);
}

#[test]
fn an_empty_array_is_zero_rules() {
    let mut cb = base();
    cb.add_rules_json("[]").unwrap();
    assert_eq!(cb.rule_count(), 0);
}

#[test]
fn bad_json_adds_none() {
    let mut cb = base();
    let error = cb.add_rules_json(r#"[{"name": "a", "lhs": "(add ?x ?y)"}]"#).unwrap_err();
    assert!(matches!(error.kind, RuleErrorKind::Format(_)), "{error}");
    assert_eq!(cb.rule_count(), 0);
}

#[test]
fn a_missing_file_is_an_io_error() {
    let mut cb = base();
    let error = cb.add_rules_file(std::path::Path::new(".tmp/no-such.json")).unwrap_err();
    assert!(matches!(error.kind, RuleErrorKind::Io(_)), "{error}");
    assert_eq!(error.rule, None);
}

#[test]
fn a_rule_file_loads() {
    let text = r#"[
        {"name": "swap", "lhs": "(add ?x ?y)", "rhs": "(add ?y ?x)"},
        {"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}
    ]"#;
    let path = temp_rule_file("rule-file-loads", text);
    let mut cb = base();
    cb.add_rules_file(&path).unwrap();
    assert_eq!(cb.rule_count(), 2);
}
