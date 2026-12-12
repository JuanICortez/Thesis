use std::path::Path;

use super::CodeBase;
use crate::rewrite::{compile_rule, parse_rules_json, RuleError, RuleErrorKind, RuleSpec};

impl CodeBase {
    /// Adds the rules, all or none; a name already added, or repeated in `rules`, is an error.
    pub fn add_rules(&mut self, rules: &[RuleSpec]) -> Result<(), RuleError> {
        let mut names: Vec<&str> = Vec::new();
        let mut compiled = Vec::new();
        for spec in rules {
            let name = spec.name.as_str();
            if self.rule_names.iter().any(|n| n == name) || names.contains(&name) {
                return Err(RuleError::new(Some(name), RuleErrorKind::Duplicate));
            }
            compiled.push(compile_rule(spec)?);
            names.push(name);
        }
        self.rule_names.extend(names.into_iter().map(str::to_string));
        self.rules.extend(compiled);
        Ok(())
    }

    /// Adds the rules of a JSON array of rule objects, all or none.
    pub fn add_rules_json(&mut self, text: &str) -> Result<(), RuleError> {
        self.add_rules(&parse_rules_json(text)?)
    }

    /// Reads the JSON file at `path` and adds its rules as `add_rules_json` does.
    pub fn add_rules_file(&mut self, path: &Path) -> Result<(), RuleError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            RuleError::new(None, RuleErrorKind::Io(format!("{}: {error}", path.display())))
        })?;
        self.add_rules_json(&text)
    }

    /// The number of rules added so far.
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }
}
