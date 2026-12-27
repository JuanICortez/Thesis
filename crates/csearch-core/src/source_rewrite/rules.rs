//! The built-in rule sets: embedded YAML, grouped into phases, compiled once.
use std::sync::OnceLock;

use ast_grep_config::{from_yaml_string, GlobalRules, RuleConfig};
use ast_grep_language::SupportLang;

const BRACE_BODIES: &str = include_str!("rules/brace_bodies.yml");
const FOR_DEFAULTS: &str = include_str!("rules/for_defaults.yml");
const CONTINUE_GETS_STEP: &str = include_str!("rules/continue_gets_step.yml");
const DESUGAR_COMPOUND_ASSIGN: &str = include_str!("rules/desugar_compound_assign.yml");
const FOR_TO_WHILE: &str = include_str!("rules/for_to_while.yml");
const DESUGAR_INCDEC: &str = include_str!("rules/desugar_incdec.yml");
const COMMA_STATEMENT: &str = include_str!("rules/comma_statement.yml");
const DO_WHILE_TO_WHILE: &str = include_str!("rules/do_while_to_while.yml");
const HOIST_VALUE_INCDEC: &str = include_str!("rules/hoist_value_incdec.yml");
const INDEX_TO_DEREF: &str = include_str!("rules/index_to_deref.yml");

/// Each phase runs to a fixed point before the next starts. A rule whose guard reads text that
/// another rule rewrites belongs to an earlier phase than that rule.
const PHASES: &[&[&str]] = &[
    &[BRACE_BODIES, FOR_DEFAULTS],
    &[CONTINUE_GETS_STEP],
    &[FOR_TO_WHILE, DO_WHILE_TO_WHILE, HOIST_VALUE_INCDEC],
    &[DESUGAR_COMPOUND_ASSIGN, DESUGAR_INCDEC, COMMA_STATEMENT],
    &[INDEX_TO_DEREF],
];

/// A parsed rule and the text of its `fix` template.
pub(super) struct CompiledRule {
    pub config: RuleConfig<SupportLang>,
    pub template: String,
}

/// Returns the compiled rules of every phase, in order.
pub(super) fn phases() -> &'static [Vec<CompiledRule>] {
    static COMPILED: OnceLock<Vec<Vec<CompiledRule>>> = OnceLock::new();
    COMPILED.get_or_init(|| PHASES.iter().map(|files| files.iter().flat_map(|yaml| compile(yaml)).collect()).collect())
}

fn compile(yaml: &str) -> Vec<CompiledRule> {
    from_yaml_string::<SupportLang>(yaml, &GlobalRules::default())
        .expect("built-in rules are valid")
        .into_iter()
        .map(|config| {
            let template = match serde_json::to_value(&config.fix) {
                Ok(serde_json::Value::String(template)) => template,
                other => panic!("built-in rule `{}` needs a plain string `fix`, got {other:?}", config.id),
            };
            CompiledRule { config, template }
        })
        .collect()
}
