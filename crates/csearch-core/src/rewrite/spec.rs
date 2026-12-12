use serde::Deserialize;

use super::error::RuleError;

/// A rule's optional condition: the condition's name and the variable names it reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    pub condition: String,
    pub args: Vec<String>,
}

/// A rewrite rule as plain data: pattern strings for each side, optional tags and condition.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSpec {
    pub name: String,
    pub lhs: String,
    pub rhs: String,
    #[serde(default)]
    pub lhs_tag: Option<String>,
    #[serde(default)]
    pub rhs_tag: Option<String>,
    #[serde(default)]
    pub when: Option<When>,
}

impl RuleSpec {
    /// Builds a rule with default tags and no condition.
    pub fn new(name: &str, lhs: &str, rhs: &str) -> RuleSpec {
        RuleSpec {
            name: name.to_string(),
            lhs: lhs.to_string(),
            rhs: rhs.to_string(),
            lhs_tag: None,
            rhs_tag: None,
            when: None,
        }
    }
}

/// Reads a JSON array of rule objects.
pub fn parse_rules_json(text: &str) -> Result<Vec<RuleSpec>, RuleError> {
    serde_json::from_str(text).map_err(|error| RuleError::format(None, error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::super::RuleErrorKind;
    use super::*;

    fn format_error(text: &str) -> RuleError {
        let error = parse_rules_json(text).unwrap_err();
        assert!(matches!(error.kind, RuleErrorKind::Format(_)), "{error}");
        assert_eq!(error.rule, None);
        error
    }

    #[test]
    fn a_minimal_rule_parses_from_json() {
        let specs = parse_rules_json(
            r#"[{"name": "mul-two", "lhs": "(mul ?a 2)", "rhs": "(add ?a ?a)"}]"#,
        )
        .unwrap();
        assert_eq!(specs, vec![RuleSpec::new("mul-two", "(mul ?a 2)", "(add ?a ?a)")]);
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
        assert_eq!((when.condition.as_str(), when.args.as_slice()), ("nonzero", &["a".to_string()][..]));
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
}
