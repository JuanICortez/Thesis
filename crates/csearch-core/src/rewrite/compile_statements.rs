use slotted_egraphs::{
    MultiBind, PartialOrder, Pattern, PoSearcher, PoSpliceApplier, PoToken, Rewrite, SlotMap,
    SpliceToken,
};

use super::compile::{check_shape, slots, variables, Rule};
use super::error::{RuleError, RuleErrorKind, Side};
use super::spec::RuleSpec;
use crate::codebase::pattern::{body_order, parse_pattern, SearchError};
use crate::lang::{splice_order, CSubset};

/// The name inside a `?name*` splice token, if `token` is one.
fn splice_name(token: &str) -> Option<&str> {
    let name = token.strip_prefix('?')?.strip_suffix('*')?;
    let bad = |c: char| c == '(' || c == ')' || c.is_whitespace();
    (!name.is_empty() && !name.contains(bad)).then_some(name)
}

/// The number of tokens in each `...`-delimited segment.
fn segment_sizes(tokens: &[String]) -> Vec<usize> {
    let mut sizes = vec![0];
    for token in tokens {
        if token.trim() == "..." {
            sizes.push(0);
        } else {
            *sizes.last_mut().unwrap() += 1;
        }
    }
    sizes
}

/// Rebuilds a `Body` over `order`, keeping the binder of the matched body.
fn rebuild_body(matched: &CSubset, to_pattern: &SlotMap, order: PartialOrder) -> CSubset {
    let slots = match matched {
        CSubset::Body(body) => body
            .slots
            .iter()
            .map(|slot| to_pattern.get(*slot).unwrap_or(*slot))
            .collect(),
        _ => Vec::new(),
    };
    CSubset::Body(MultiBind { slots, elem: order })
}

/// Parses and shape-checks one pattern token.
fn parse_token(text: &str, side: Side, rule: &str) -> Result<Pattern<CSubset>, RuleError> {
    let fail = |kind| RuleError::new(Some(rule), kind);
    let pattern = parse_pattern(text).map_err(|error| {
        let detail = match error {
            SearchError::Pattern(text) => text,
            other => format!("{other:?}"),
        };
        fail(RuleErrorKind::Pattern { side, detail })
    })?;
    check_shape(&pattern, side).map_err(fail)?;
    Ok(pattern)
}

/// Validates a token-list rule and builds its searcher and splice applier.
pub(super) fn compile_statement_rule(
    spec: &RuleSpec,
    lhs: &[String],
    rhs: &[String],
) -> Result<Rule, RuleError> {
    let name = spec.name.as_str();
    let fail = |kind| RuleError::new(Some(name), kind);
    let shape = |message: &str| fail(RuleErrorKind::Shape(message.to_string()));

    if spec.when.is_some() {
        return Err(shape("conditions are not supported on token-list rules"));
    }
    if lhs.iter().any(|token| splice_name(token.trim()).is_some()) {
        return Err(shape("a splice is only allowed in the rhs"));
    }
    let lhs_segments = segment_sizes(lhs);
    let rhs_segments = segment_sizes(rhs);
    if lhs_segments.iter().sum::<usize>() == 0 {
        return Err(shape("the lhs needs at least one pattern token"));
    }
    if lhs_segments.len() != rhs_segments.len() {
        return Err(shape("both sides need the same number of `...`"));
    }
    if lhs_segments.iter().zip(&rhs_segments).any(|(l, r)| *l == 0 && *r > 0) {
        return Err(shape("an rhs segment needs a non-empty lhs segment to anchor it"));
    }

    let mut pattern = Vec::new();
    let mut lhs_patterns = Vec::new();
    for token in lhs {
        match token.trim() {
            "..." => pattern.push(PoToken::Ellipsis),
            text => {
                let parsed = parse_token(text, Side::Lhs, name)?;
                lhs_patterns.push(parsed.clone());
                pattern.push(PoToken::Elem(parsed));
            }
        }
    }

    let mut rewrite = Vec::new();
    for token in rhs {
        rewrite.push(match (token.trim(), splice_name(token.trim())) {
            ("...", _) => SpliceToken::Ellipsis,
            (_, Some(splice)) => SpliceToken::Splice(splice.to_string()),
            (text, None) => SpliceToken::Elem(parse_token(text, Side::Rhs, name)?),
        });
    }

    let lhs_slots: Vec<_> = lhs_patterns.iter().flat_map(slots).collect();
    let bound: Vec<String> = lhs_patterns.iter().flat_map(variables).collect();
    for token in &rewrite {
        match token {
            SpliceToken::Ellipsis => {}
            SpliceToken::Elem(pattern) => {
                if let Some(slot) = slots(pattern).into_iter().find(|s| !lhs_slots.contains(s)) {
                    return Err(fail(RuleErrorKind::Shape(format!(
                        "slot {slot:?} appears in the rhs but not in the lhs"
                    ))));
                }
                if let Some(unbound) = variables(pattern).into_iter().find(|v| !bound.contains(v)) {
                    return Err(fail(RuleErrorKind::UnboundVariable(unbound)));
                }
            }
            SpliceToken::Splice(splice) => {
                if !bound.contains(splice) {
                    return Err(fail(RuleErrorKind::UnboundVariable(splice.clone())));
                }
            }
        }
    }

    let searcher = PoSearcher {
        pattern,
        get_po: body_order,
    };
    let applier = PoSpliceApplier {
        rewrite,
        lhs_segments,
        rebuild: rebuild_body,
        get_splice: splice_order,
    };
    Ok(Rewrite::from_parts(searcher, applier))
}
