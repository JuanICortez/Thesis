use std::fmt;

/// Which side of a rule an error is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Lhs,
    Rhs,
}

/// Why a rule could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleErrorKind {
    Io(String),
    Format(String),
    UnknownTag {
        side: Side,
        tag: String,
        known: Vec<&'static str>,
    },
    Pattern {
        side: Side,
        detail: String,
    },
    Shape(String),
    UnboundVariable(String),
    UnknownCondition(String),
    ConditionArity {
        condition: String,
        expected: usize,
        found: usize,
    },
    Duplicate,
}

/// A rule-loading failure, with the rule's name once it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    pub rule: Option<String>,
    pub kind: RuleErrorKind,
}

impl RuleError {
    /// Builds an error for `rule`, or for no particular rule when `None`.
    pub(crate) fn new(rule: Option<&str>, kind: RuleErrorKind) -> RuleError {
        RuleError {
            rule: rule.map(str::to_string),
            kind,
        }
    }

    /// Builds a format error for `rule`.
    pub(crate) fn format(rule: Option<&str>, message: impl Into<String>) -> RuleError {
        RuleError::new(rule, RuleErrorKind::Format(message.into()))
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::Lhs => "lhs",
            Side::Rhs => "rhs",
        })
    }
}

impl fmt::Display for RuleErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuleErrorKind::Io(message) => write!(f, "cannot read rules: {message}"),
            RuleErrorKind::Format(message) => write!(f, "malformed rules: {message}"),
            RuleErrorKind::UnknownTag { side, tag, known } => {
                let known: Vec<String> = known.iter().map(|k| format!("@{k}")).collect();
                write!(f, "unknown tag @{tag} on the {side}; known tags: {}", known.join(", "))
            }
            RuleErrorKind::Pattern { side, detail } => {
                write!(f, "the {side} is not a valid pattern: {detail}")
            }
            RuleErrorKind::Shape(message) => write!(f, "{message}"),
            RuleErrorKind::UnboundVariable(name) => {
                write!(f, "variable ?{name} is not bound by the lhs")
            }
            RuleErrorKind::UnknownCondition(name) => write!(f, "unknown condition `{name}`"),
            RuleErrorKind::ConditionArity {
                condition,
                expected,
                found,
            } => write!(f, "condition `{condition}` takes {expected} argument(s), found {found}"),
            RuleErrorKind::Duplicate => write!(f, "a rule with this name already exists"),
        }
    }
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.rule {
            Some(name) => write!(f, "rule `{name}`: {}", self.kind),
            None => write!(f, "{}", self.kind),
        }
    }
}

impl std::error::Error for RuleError {}
