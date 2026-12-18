use slotted_egraphs::{
    ConditionalApplier, Language, Pattern, PatternApplier, Rewrite, Searcher, Slot,
};

use super::compile_statements::compile_statement_rule;
use super::conditions::{condition, Cond};
use super::error::{RuleError, RuleErrorKind, Side};
use super::spec::{RuleSide, RuleSpec};
use super::tags::{lhs_tag, rhs_tag};
use crate::analysis::CAnalysis;
use crate::lang::CSubset;

pub(super) type Rule = Rewrite<CSubset, CAnalysis>;

/// Parses one side's pattern string.
fn parse_side(side: Side, text: &str, rule: &str) -> Result<Pattern<CSubset>, RuleError> {
    Pattern::parse(text).map_err(|error| {
        let detail = format!("{error:?}");
        RuleError::new(Some(rule), RuleErrorKind::Pattern { side, detail })
    })
}

/// Rejects substitutions and nodes with more children than the language gives them.
pub(super) fn check_shape(pattern: &Pattern<CSubset>, side: Side) -> Result<(), RuleErrorKind> {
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
        Pattern::Po { .. } => Err(RuleErrorKind::Shape(
            "`...` inside a body is only supported in searches".to_string(),
        )),
    }
}

/// The slots written anywhere in `pattern`.
pub(super) fn slots(pattern: &Pattern<CSubset>) -> Vec<Slot> {
    match pattern {
        Pattern::PVar(_) => Vec::new(),
        Pattern::Subst(body, from, to) => [body, from, to].into_iter().flat_map(|p| slots(p)).collect(),
        Pattern::ENode(node, children) => node
            .all_slot_occurrences()
            .into_iter()
            .chain(children.iter().flat_map(slots))
            .collect(),
        Pattern::Po { .. } => Vec::new(),
    }
}

/// The pattern variable names bound by `pattern`.
pub(super) fn variables(pattern: &Pattern<CSubset>) -> Vec<String> {
    <Pattern<CSubset> as Searcher<CSubset, CAnalysis>>::vars(pattern)
}

/// Validates `spec` and builds the fork rewrite: a Searcher for the lhs, an Applier for the rhs.
pub(crate) fn compile_rule(spec: &RuleSpec) -> Result<Rule, RuleError> {
    let name = spec.name.as_str();
    if name.trim().is_empty() {
        return Err(RuleError::format(None, "a rule needs a non-empty name"));
    }
    let fail = |kind| RuleError::new(Some(name), kind);

    lhs_tag(spec.lhs_tag.as_deref(), &spec.lhs).map_err(fail)?;
    rhs_tag(spec.rhs_tag.as_deref(), &spec.rhs).map_err(fail)?;

    let (lhs_text, rhs_text) = match (&spec.lhs, &spec.rhs) {
        (RuleSide::Pattern(lhs), RuleSide::Pattern(rhs)) => (lhs, rhs),
        (RuleSide::Statements(lhs), RuleSide::Statements(rhs)) => {
            return compile_statement_rule(spec, lhs, rhs)
        }
        _ => {
            return Err(fail(RuleErrorKind::Shape(
                "both sides must be patterns or both must be token lists".to_string(),
            )))
        }
    };
    let lhs = parse_side(Side::Lhs, lhs_text, name)?;
    let rhs = parse_side(Side::Rhs, rhs_text, name)?;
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

