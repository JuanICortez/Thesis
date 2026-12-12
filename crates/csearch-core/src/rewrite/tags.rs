use super::error::{RuleErrorKind, Side};

/// The Searcher a rule's lhs builds; each tag in the table below is one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LhsTag {
    Pat,
}

/// The Applier a rule's rhs builds; each tag in the table below is one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RhsTag {
    Pat,
}

const LHS_TAGS: [&str; 1] = ["pat"];
const RHS_TAGS: [&str; 1] = ["pat"];

/// Drops one leading `@` so `"@pat"` and `"pat"` name the same tag.
fn bare(tag: Option<&str>) -> Option<&str> {
    tag.map(|t| t.strip_prefix('@').unwrap_or(t))
}

/// Resolves the lhs tag (`None` is `pat`) to a Searcher kind.
pub(super) fn lhs_tag(tag: Option<&str>) -> Result<LhsTag, RuleErrorKind> {
    match bare(tag) {
        None | Some("pat") => Ok(LhsTag::Pat),
        Some(other) => Err(RuleErrorKind::UnknownTag {
            side: Side::Lhs,
            tag: other.to_string(),
            known: LHS_TAGS.to_vec(),
        }),
    }
}

/// Resolves the rhs tag (`None` is `pat`) to an Applier kind.
pub(super) fn rhs_tag(tag: Option<&str>) -> Result<RhsTag, RuleErrorKind> {
    match bare(tag) {
        None | Some("pat") => Ok(RhsTag::Pat),
        Some(other) => Err(RuleErrorKind::UnknownTag {
            side: Side::Rhs,
            tag: other.to_string(),
            known: RHS_TAGS.to_vec(),
        }),
    }
}
