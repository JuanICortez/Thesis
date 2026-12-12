use slotted_egraphs::{
    ConditionalApplier, Language, Pattern, PatternApplier, Rewrite, Searcher, Slot,
};

use super::conditions::{condition, Cond};
use super::error::{RuleError, RuleErrorKind, Side};
use super::spec::RuleSpec;
use super::tags::{lhs_tag, rhs_tag};
use crate::analysis::CAnalysis;
use crate::lang::CSubset;

type Rule = Rewrite<CSubset, CAnalysis>;

/// Parses one side's pattern string.
fn parse_side(side: Side, text: &str, rule: &str) -> Result<Pattern<CSubset>, RuleError> {
    Pattern::parse(text).map_err(|error| {
        let detail = format!("{error:?}");
        RuleError::new(Some(rule), RuleErrorKind::Pattern { side, detail })
    })
}

/// Rejects substitutions and nodes with more children than the language gives them.
fn check_shape(pattern: &Pattern<CSubset>, side: Side) -> Result<(), RuleErrorKind> {
    match pattern {
        Pattern::PVar(_) => Ok(()),
        Pattern::Subst(..) => Err(RuleErrorKind::Shape(format!(
            "a substitution [x := t] is not allowed in the {side}"
        ))),
        Pattern::ENode(node, children) => {
            let expected = node.applied_id_occurrences().len();
            if children.len() != expected {
                return Err(RuleErrorKind::Shape(format!(
                    "`{node:?}` in the {side} has {} children, expected {expected}",
                    children.len()
                )));
            }
            children.iter().try_for_each(|child| check_shape(child, side))
        }
    }
}

/// The slots written anywhere in `pattern`.
fn slots(pattern: &Pattern<CSubset>) -> Vec<Slot> {
    match pattern {
        Pattern::PVar(_) => Vec::new(),
        Pattern::Subst(body, from, to) => [body, from, to].into_iter().flat_map(|p| slots(p)).collect(),
        Pattern::ENode(node, children) => node
            .all_slot_occurrences()
            .into_iter()
            .chain(children.iter().flat_map(slots))
            .collect(),
    }
}

/// The pattern variable names bound by `pattern`.
fn variables(pattern: &Pattern<CSubset>) -> Vec<String> {
    <Pattern<CSubset> as Searcher<CSubset, CAnalysis>>::vars(pattern)
}

/// Validates `spec` and builds the fork rewrite: a Searcher for the lhs, an Applier for the rhs.
pub(crate) fn compile_rule(spec: &RuleSpec) -> Result<Rule, RuleError> {
    let name = spec.name.as_str();
    if name.trim().is_empty() {
        return Err(RuleError::format(None, "a rule needs a non-empty name"));
    }
    let fail = |kind| RuleError::new(Some(name), kind);

    lhs_tag(spec.lhs_tag.as_deref()).map_err(fail)?;
    rhs_tag(spec.rhs_tag.as_deref()).map_err(fail)?;

    let lhs = parse_side(Side::Lhs, &spec.lhs, name)?;
    let rhs = parse_side(Side::Rhs, &spec.rhs, name)?;
    if matches!(lhs, Pattern::PVar(_)) {
        return Err(fail(RuleErrorKind::Shape(
            "the lhs is a bare variable, which matches everything".to_string(),
        )));
    }
    check_shape(&lhs, Side::Lhs).map_err(fail)?;
    check_shape(&rhs, Side::Rhs).map_err(fail)?;

    let lhs_slots = slots(&lhs);
    if let Some(slot) = slots(&rhs).into_iter().find(|slot| !lhs_slots.contains(slot)) {
        return Err(fail(RuleErrorKind::Shape(format!(
            "slot {slot:?} appears in the rhs but not in the lhs"
        ))));
    }

    let bound = variables(&lhs);
    if let Some(unbound) = variables(&rhs).into_iter().find(|v| !bound.contains(v)) {
        return Err(fail(RuleErrorKind::UnboundVariable(unbound)));
    }

    let cond: Cond = match &spec.when {
        None => Box::new(|_, _| true),
        Some(when) => {
            let args: Vec<String> =
                when.args.iter().map(|a| a.trim_start_matches('?').to_string()).collect();
            let cond = condition(&when.condition, &args).map_err(fail)?;
            if let Some(unbound) = args.iter().find(|v| !bound.contains(v)) {
                return Err(fail(RuleErrorKind::UnboundVariable(unbound.clone())));
            }
            cond
        }
    };

    let applier = PatternApplier {
        lhs: lhs.clone(),
        rhs,
        rule_name: spec.name.clone(),
    };
    Ok(Rewrite::from_parts(lhs, ConditionalApplier { applier, cond }))
}

#[cfg(test)]
mod tests {
    use super::super::spec::When;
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
            RuleErrorKind::UnknownTag { side: Side::Lhs, tag: "multi".into(), known: vec!["pat"] }
        );
        let mut spec = rule("(mul ?a 2)", "(add ?a ?a)");
        spec.rhs_tag = Some("seq".to_string());
        let error = named_r(spec);
        assert!(matches!(error.kind, RuleErrorKind::UnknownTag { side: Side::Rhs, .. }), "{error}");
    }

    #[test]
    fn an_empty_name_is_a_format_error() {
        let error = error_of(RuleSpec::new("  ", "(mul ?a 2)", "?a"));
        assert!(matches!(error.kind, RuleErrorKind::Format(_)), "{error}");
    }

    #[test]
    fn a_bad_pattern_names_the_side() {
        match named_r(rule("(frobnicate ?a)", "?a")).kind {
            RuleErrorKind::Pattern { side: Side::Lhs, detail } => {
                assert!(detail.contains("frobnicate"), "{detail}")
            }
            other => panic!("{other:?}"),
        }
        let error = named_r(rule("(mul ?a 2)", "(frobnicate ?a)"));
        assert!(matches!(error.kind, RuleErrorKind::Pattern { side: Side::Rhs, .. }), "{error}");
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
        assert_eq!(error.kind, RuleErrorKind::UnknownCondition("frobnicate".into()));
    }

    #[test]
    fn a_condition_with_the_wrong_arity_is_rejected() {
        let error = named_r(when(rule("(add ?a ?b)", "?a"), "nonzero", &["a", "b"]));
        assert!(matches!(error.kind, RuleErrorKind::ConditionArity { found: 2, .. }), "{error}");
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
            assert!(matches!(error.kind, RuleErrorKind::Pattern { .. }), "{lhs} {rhs}: {error}");
        }
    }

    #[test]
    fn too_many_children_is_a_shape_error() {
        for (lhs, rhs) in [("(add ?a ?b ?c)", "?a"), ("(add ?a ?b)", "(add ?a ?b ?a)")] {
            let error = named_r(rule(lhs, rhs));
            assert!(matches!(error.kind, RuleErrorKind::Shape(_)), "{lhs} {rhs}: {error}");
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
            assert!(matches!(error.kind, RuleErrorKind::Shape(_)), "{lhs} {rhs}: {error}");
        }
    }
}
