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
