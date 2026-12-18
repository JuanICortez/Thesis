use serde::Deserialize;

use super::error::RuleError;

/// A rule's optional condition: the condition's name and the variable names it reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    pub condition: String,
    pub args: Vec<String>,
}

/// One side of a rule: a single pattern string, or a list of statement tokens.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum RuleSide {
    Pattern(String),
    Statements(Vec<String>),
}

/// A rewrite rule as plain data: a pattern or token list for each side, optional tags and condition.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSpec {
    pub name: String,
    pub lhs: RuleSide,
    pub rhs: RuleSide,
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
            lhs: RuleSide::Pattern(lhs.to_string()),
            rhs: RuleSide::Pattern(rhs.to_string()),
            lhs_tag: None,
            rhs_tag: None,
            when: None,
        }
    }

    /// Builds a token-list rule with default tags and no condition.
    pub fn statements(name: &str, lhs: &[&str], rhs: &[&str]) -> RuleSpec {
        let tokens = |side: &[&str]| RuleSide::Statements(side.iter().map(|t| t.to_string()).collect());
        RuleSpec {
            lhs: tokens(lhs),
            rhs: tokens(rhs),
            ..RuleSpec::new(name, "", "")
        }
    }
}

/// Reads a JSON array of rule objects.
pub fn parse_rules_json(text: &str) -> Result<Vec<RuleSpec>, RuleError> {
    serde_json::from_str(text).map_err(|error| RuleError::format(None, error.to_string()))
}
