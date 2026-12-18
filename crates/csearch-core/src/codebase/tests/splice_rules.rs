use slotted_egraphs::StopReason;

use super::*;
use crate::codebase::SaturationLimits;
use crate::rewrite::RuleSpec;

const IF_THEN_RETURN: &str = "(if ?c (body (return ?a)) (body))";

fn drop_else() -> RuleSpec {
    RuleSpec::statements(
        "drop-else",
        &["...", "(if ?c (body (return ?a)) ?e)", "..."],
        &["...", IF_THEN_RETURN, "?e*", "..."],
    )
}

fn saturated(src: &str) -> CodeBase {
    let mut cb = code_base(src);
    cb.add_rules(&[drop_else()]).unwrap();
    cb.saturate(&SaturationLimits::default()).unwrap();
    cb
}

fn unsaturated(src: &str) -> CodeBase {
    let mut cb = code_base(src);
    cb.add_rules(&[drop_else()]).unwrap();
    cb
}

const SINGLE_RETURN_ELSE: &str =
    "int f(int x, int y) { if (x + y > 20) { return 1; } else { return 2; } }";
const STATEMENT_BEFORE: &str =
    "int f(int x, int y) { y = 0; if (x + y > 20) { return 1; } else { return 2; } }";
const STATEMENT_AFTER: &str =
    "int f(int x, int y) { if (x + y > 20) { return 1; } else { return 2; } y = 0; }";
const MULTI_STATEMENT_ELSE: &str =
    "int f(int x, int y) { if (x + y > 20) { return 1; } else { y = 0; return 2; } }";
const ELSE_IF_CHAIN: &str = "int f(int x, int y) { if (x + y > 20) { return 1; } \
     else if (y) { return 2; } else { return 3; } }";

fn flat_cases() -> Vec<(&'static str, &'static str, Vec<&'static str>)> {
    vec![
        (
            "single-return else",
            SINGLE_RETURN_ELSE,
            vec!["...", IF_THEN_RETURN, "(return ?b)"],
        ),
        (
            "statement before",
            STATEMENT_BEFORE,
            vec!["...", IF_THEN_RETURN, "(return ?b)"],
        ),
        (
            "statement after",
            STATEMENT_AFTER,
            vec!["...", IF_THEN_RETURN, "(return ?b)", "(assign ?l ?r)"],
        ),
        (
            "multi-statement else",
            MULTI_STATEMENT_ELSE,
            vec!["...", IF_THEN_RETURN, "(assign ?l ?r)", "(return ?b)"],
        ),
        (
            "else-if chain",
            ELSE_IF_CHAIN,
            vec!["...", IF_THEN_RETURN, "(if ?c2 ?t2 ?e2)"],
        ),
    ]
}

#[test]
fn flat_form_appears_only_after_saturation() {
    for (label, src, query) in flat_cases() {
        assert_eq!(
            unsaturated(src).search_statements(&query).unwrap().len(),
            0,
            "{label}: before saturation"
        );
        assert_eq!(
            saturated(src).search_statements(&query).unwrap().len(),
            1,
            "{label}: after saturation"
        );
    }
}

#[test]
fn the_original_form_still_matches_after_saturation() {
    let query = ["(if ?c (body (return ?a)) (body (return ?b)))"];
    assert_eq!(
        saturated(SINGLE_RETURN_ELSE).search_statements(&query).unwrap().len(),
        1
    );
}

#[test]
fn a_then_branch_that_is_not_a_return_is_not_rewritten() {
    let src = "int f(int x, int y) { if (x + y > 20) { x = 1; } else { return 2; } }";
    let query = ["...", "(if ?c (body (assign ?l ?r)) (body))", "(return ?b)"];
    assert_eq!(saturated(src).search_statements(&query).unwrap().len(), 0);
}

const ELSE_WITH_DECLARATION: &str = "int f(int x, int y) { if (x + y > 20) { return 1; } \
     else { int z; z = 2; return z; } }";

#[test]
fn an_else_that_declares_a_variable_is_spliced() {
    let src = ELSE_WITH_DECLARATION;
    let query = [
        "...",
        IF_THEN_RETURN,
        "(declare ?d)",
        "(assign ?l ?r)",
        "(return ?b)",
    ];
    assert_eq!(saturated(src).search_statements(&query).unwrap().len(), 1);
}

#[test]
fn saturation_with_the_rule_reaches_saturated() {
    let mut cb = code_base(SINGLE_RETURN_ELSE);
    cb.add_rules(&[drop_else()]).unwrap();
    let report = cb.saturate(&SaturationLimits::default()).unwrap();
    assert!(matches!(report.stop_reason, StopReason::Saturated), "{:?}", report.stop_reason);
}

#[test]
fn a_rule_file_with_arrays_loads() {
    let mut cb = code_base(SINGLE_RETURN_ELSE);
    cb.add_rules_json(include_str!("../../../../../examples/rules-splice.json"))
        .unwrap();
    assert_eq!(cb.rule_count(), 1);
}

fn body_binder_counts(cb: &CodeBase) -> Vec<Vec<usize>> {
    let eg = &cb.egraph;
    eg.ids()
        .into_iter()
        .map(|id| {
            eg.enodes_applied(&eg.mk_identity_applied_id(id))
                .iter()
                .filter_map(|node| match node {
                    crate::lang::CSubset::Body(body) => Some(body.slots.len()),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

fn assert_binders_agree(cb: &CodeBase) {
    let counts = body_binder_counts(cb);
    assert!(counts.iter().flatten().any(|&n| n > 0), "the function body binds slots");
    for class in &counts {
        assert!(class.windows(2).all(|pair| pair[0] == pair[1]), "{class:?}");
    }
}

#[test]
fn a_rebuilt_function_body_keeps_its_binder() {
    assert_binders_agree(&saturated(SINGLE_RETURN_ELSE));
}

#[test]
fn splicing_an_else_with_a_declaration_keeps_the_binder() {
    assert_binders_agree(&saturated(ELSE_WITH_DECLARATION));
}
