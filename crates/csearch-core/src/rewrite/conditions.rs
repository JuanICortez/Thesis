use slotted_egraphs::{EGraph, Subst};

use super::error::RuleErrorKind;
use crate::analysis::CAnalysis;
use crate::lang::CSubset;

/// A rule's `:when` check, run on each match before the rhs is applied.
pub(super) type Cond = Box<dyn Fn(&Subst, &EGraph<CSubset, CAnalysis>) -> bool>;

/// Returns the single variable name of a one-argument condition, or an arity error.
fn one_variable(name: &str, args: &[String]) -> Result<String, RuleErrorKind> {
    match args {
        [variable] => Ok(variable.clone()),
        _ => Err(RuleErrorKind::ConditionArity {
            condition: name.to_string(),
            expected: 1,
            found: args.len(),
        }),
    }
}

/// Returns the two variable names of a two-argument condition, or an arity error.
fn two_variables(name: &str, args: &[String]) -> Result<(String, String), RuleErrorKind> {
    match args {
        [first, second] => Ok((first.clone(), second.clone())),
        _ => Err(RuleErrorKind::ConditionArity {
            condition: name.to_string(),
            expected: 2,
            found: args.len(),
        }),
    }
}

/// Tells whether constant `next` directly follows constant `value` in a run of consecutive integers.
fn is_successor(value: i64, next: i64) -> bool {
    if value == i64::MAX {
        false
    } else {
        next == value + 1
    }
}

/// Reads the constant value constant folding has recorded for the class bound to `variable`.
fn known_constant(subst: &Subst, eg: &EGraph<CSubset, CAnalysis>, variable: &str) -> Option<i64> {
    eg.analysis_data(subst[variable].id).0
}

/// Builds the check for condition `name` over the variable names `args`.
pub(super) fn condition(name: &str, args: &[String]) -> Result<Cond, RuleErrorKind> {
    match name {
        "const" => {
            let variable = one_variable(name, args)?;
            Ok(Box::new(move |subst, eg| {
                known_constant(subst, eg, variable.as_str()).is_some()
            }))
        }
        "nonzero" => {
            let variable = one_variable(name, args)?;
            Ok(Box::new(move |subst, eg| {
                match known_constant(subst, eg, variable.as_str()) {
                    Some(n) => n != 0,
                    None => false,
                }
            }))
        }
        "successor" => {
            let (value, next) = two_variables(name, args)?;
            Ok(Box::new(move |subst, eg| {
                match (
                    known_constant(subst, eg, value.as_str()),
                    known_constant(subst, eg, next.as_str()),
                ) {
                    (Some(a), Some(b)) => is_successor(a, b),
                    _ => false,
                }
            }))
        }
        _ => Err(RuleErrorKind::UnknownCondition(name.to_string())),
    }
}
