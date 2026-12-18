use super::error::{RuleErrorKind, Side};
use super::spec::RuleSide;

/// The Searcher a rule's lhs builds; each tag in the table below is one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LhsTag {
    Pat,
    Po,
}

/// The Applier a rule's rhs builds; each tag in the table below is one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RhsTag {
    Pat,
    Po,
}

const LHS_TAGS: [&str; 2] = ["pat", "po"];
const RHS_TAGS: [&str; 2] = ["pat", "po"];

/// Drops one leading `@` so `"@pat"` and `"pat"` name the same tag.
fn bare(tag: Option<&str>) -> Option<&str> {
    tag.map(|t| t.strip_prefix('@').unwrap_or(t))
}

/// Rejects a tag whose form (pattern or token list) differs from the side it is on.
fn agree(side: Side, is_po: bool, rule_side: &RuleSide) -> Result<(), RuleErrorKind> {
    let is_list = matches!(rule_side, RuleSide::Statements(_));
    if is_po == is_list {
        return Ok(());
    }
    let (form, tag) = if is_list { ("token list", "@pat") } else { ("pattern", "@po") };
    Err(RuleErrorKind::Shape(format!("the {side} is a {form}, which the tag {tag} does not fit")))
}

/// Resolves the lhs tag to a Searcher kind; `None` follows the side's form.
pub(super) fn lhs_tag(tag: Option<&str>, side: &RuleSide) -> Result<LhsTag, RuleErrorKind> {
    let resolved = match (bare(tag), side) {
        (Some("pat"), _) | (None, RuleSide::Pattern(_)) => LhsTag::Pat,
        (Some("po"), _) | (None, RuleSide::Statements(_)) => LhsTag::Po,
        (Some(other), _) => {
            return Err(RuleErrorKind::UnknownTag {
                side: Side::Lhs,
                tag: other.to_string(),
                known: LHS_TAGS.to_vec(),
            })
        }
    };
    agree(Side::Lhs, resolved == LhsTag::Po, side)?;
    Ok(resolved)
}

/// Resolves the rhs tag to an Applier kind; `None` follows the side's form.
pub(super) fn rhs_tag(tag: Option<&str>, side: &RuleSide) -> Result<RhsTag, RuleErrorKind> {
    let resolved = match (bare(tag), side) {
        (Some("pat"), _) | (None, RuleSide::Pattern(_)) => RhsTag::Pat,
        (Some("po"), _) | (None, RuleSide::Statements(_)) => RhsTag::Po,
        (Some(other), _) => {
            return Err(RuleErrorKind::UnknownTag {
                side: Side::Rhs,
                tag: other.to_string(),
                known: RHS_TAGS.to_vec(),
            })
        }
    };
    agree(Side::Rhs, resolved == RhsTag::Po, side)?;
    Ok(resolved)
}
