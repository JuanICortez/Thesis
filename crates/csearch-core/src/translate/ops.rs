//! The operator tables: treecparser's operators onto the CAst's.

use treecparser::ops::{AssignOp as CAssignOp, BinOp as CBinOp, UnOp};

use crate::cast::{AssignOp, BinOp, IncDecOp};

/// Maps a treecparser compound-assignment operator onto the CAst's.
///
/// `None` means the operator has no [`BinOp`] to desugar into, which is
/// exactly the set that stays `Unsupported`: `%=`, `&=`, `|=`, `^=`, `<<=`,
/// `>>=`. Plain `=` is not a compound assignment and is handled by the caller.
pub(super) fn compound_assign_op(op: CAssignOp) -> Option<AssignOp> {
    match op {
        CAssignOp::Add => Some(AssignOp::Add),
        CAssignOp::Sub => Some(AssignOp::Sub),
        CAssignOp::Mul => Some(AssignOp::Mul),
        CAssignOp::Div => Some(AssignOp::Div),
        _ => None,
    }
}

/// Maps a prefix or postfix `++`/`--` onto [`IncDecOp`]; the caller has
/// already matched on those four operators.
pub(super) fn inc_dec_op(op: UnOp) -> IncDecOp {
    if matches!(op, UnOp::PreInc | UnOp::PostInc) {
        IncDecOp::Inc
    } else {
        IncDecOp::Dec
    }
}

/// `None` for the bitwise operators, and `&&`/`||` — see [`BinOp`] for
/// why the last two are a decision rather than a gap.
pub(super) fn binary_op(op: CBinOp) -> Option<BinOp> {
    match op {
        CBinOp::Add => Some(BinOp::Add),
        CBinOp::Sub => Some(BinOp::Sub),
        CBinOp::Mul => Some(BinOp::Mul),
        CBinOp::Div => Some(BinOp::Div),
        CBinOp::Mod => Some(BinOp::Mod),
        CBinOp::Shl => Some(BinOp::Shl),
        CBinOp::Shr => Some(BinOp::Shr),
        CBinOp::Lt => Some(BinOp::Lt),
        CBinOp::Gt => Some(BinOp::Gt),
        CBinOp::Le => Some(BinOp::Le),
        CBinOp::Ge => Some(BinOp::Ge),
        CBinOp::Eq => Some(BinOp::Eq),
        CBinOp::Ne => Some(BinOp::Ne),
        CBinOp::And => Some(BinOp::And),
        CBinOp::Or => Some(BinOp::Or),
        _ => None,
    }
}
