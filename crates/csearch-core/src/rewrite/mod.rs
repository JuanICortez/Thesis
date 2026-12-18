//! User rewrite rules: plain-data specs, validated and compiled into fork rewrites.

mod compile;
mod compile_statements;
mod conditions;
mod error;
mod spec;
mod tags;
#[cfg(test)]
mod tests;

pub use error::{RuleError, RuleErrorKind, Side};
pub use spec::{parse_rules_json, RuleSide, RuleSpec, When};

pub(crate) use compile::compile_rule;
