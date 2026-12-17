use slotted_egraphs::{Analysis, EGraph, Id, SmallHashSet};

use super::span::Span;
use crate::lang::CSubset;

// #[derive(Default, Clone)]
// struct ConstFolding;
// #[derive(Default, Clone)]
// struct SpanAnalysis;

/// Constant values and source spans per e-class; `materialize_constants` also adds each known constant as a `Num` node.
#[derive(Default, Clone)]
pub struct CAnalysis {
    pub materialize_constants: bool,
}

/// `x << n` when `n` is in `0..64` and no set bit is shifted out.
fn shift_left(x: i64, n: i64) -> Option<i64> {
    let n = u32::try_from(n).ok()?;
    let shifted = x.checked_shl(n)?;
    (shifted >> n == x).then_some(shifted)
}

/// `x >> n` (arithmetic) when `n` is in `0..64`.
fn shift_right(x: i64, n: i64) -> Option<i64> {
    x.checked_shr(u32::try_from(n).ok()?)
}

impl Analysis<CSubset> for CAnalysis {
    type Data = (Option<i64>, SmallHashSet<Span>);

    fn make(eg: &EGraph<CSubset, Self>, enode: &CSubset) -> Self::Data {
        let apply_bin_op = |lhs_id: Id, rhs_id: Id, op: fn(i64, i64) -> Option<i64>| {
            let lhs_val = eg.analysis_data(lhs_id).0;
            let rhs_val = eg.analysis_data(rhs_id).0;

            lhs_val.zip(rhs_val).and_then(|(x, y)| op(x, y))
        };

        let const_data = match enode {
            CSubset::Num(n) => Some(*n),
            CSubset::Add(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, i64::checked_add),
            CSubset::Sub(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, i64::checked_sub),
            CSubset::Mul(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, i64::checked_mul),
            // `checked_div` also covers `i64::MIN / -1`, which overflows.
            CSubset::Div(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, i64::checked_div),
            CSubset::Mod(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, i64::checked_rem),
            CSubset::Shl(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, shift_left),
            CSubset::Shr(lhs, rhs) => apply_bin_op(lhs.id, rhs.id, shift_right),
            _ => None,
        };

        let span_data = SmallHashSet::default();
        (const_data, span_data)
    }

    fn merge(lnode: Self::Data, rnode: Self::Data) -> Self::Data {
        let const_value = match (lnode.0, rnode.0) {
            (Some(x), Some(y)) => {
                assert_eq!(x, y);
                Some(x)
            }
            (Some(x), _) => Some(x),
            (_, Some(y)) => Some(y),
            (_, _) => None,
        };

        let mut span_data = lnode.1;
        span_data.extend(rnode.1);

        (const_value, span_data)
    }

    fn modify(eg: &mut EGraph<CSubset, Self>, id: Id) {
        if !eg.analysis.materialize_constants {
            return;
        }
        let value = eg.analysis_data(id).0;
        if let Some(n) = value {
            let added = eg.add(CSubset::Num(n));
            let this = eg.mk_identity_applied_id(id);
            eg.union(&added, &this);
        }
    }
}

#[cfg(test)]
mod tests {
    use slotted_egraphs::RecExpr;

    use super::*;

    fn add(eg: &mut EGraph<CSubset, CAnalysis>, text: &str) -> slotted_egraphs::AppliedId {
        eg.add_expr(RecExpr::<CSubset>::parse(text).unwrap())
    }

    #[test]
    fn constants_are_known_but_not_unioned_by_default() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let sum = add(&mut eg, "(add 1 1)");
        let two = add(&mut eg, "2");
        assert_eq!(eg.analysis_data(sum.id).0, Some(2));
        assert!(!eg.eq(&sum, &two));
    }

    #[test]
    fn materializing_unions_the_constant_with_the_expression() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis {
            materialize_constants: true,
        });
        let sum = add(&mut eg, "(add 1 1)");
        let two = add(&mut eg, "2");
        assert!(eg.eq(&sum, &two));
    }

    #[test]
    fn nested_arithmetic_is_known_without_materializing() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let expr = add(&mut eg, "(mul (add 1 1) 3)");
        assert_eq!(eg.analysis_data(expr.id).0, Some(6));
    }

    #[test]
    fn remainder_follows_c_truncation() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let pos = add(&mut eg, "(mod 7 3)");
        let neg = add(&mut eg, "(mod (sub 0 7) 3)");
        assert_eq!(eg.analysis_data(pos.id).0, Some(1));
        assert_eq!(eg.analysis_data(neg.id).0, Some(-1));
    }

    #[test]
    fn remainder_by_zero_is_not_a_constant() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let expr = add(&mut eg, "(mod 7 0)");
        assert_eq!(eg.analysis_data(expr.id).0, None);
    }

    #[test]
    fn shifts_fold_when_the_result_is_defined() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let left = add(&mut eg, "(shl 1 3)");
        let right = add(&mut eg, "(shr 16 2)");
        let negative = add(&mut eg, "(shr (sub 0 8) 1)");
        assert_eq!(eg.analysis_data(left.id).0, Some(8));
        assert_eq!(eg.analysis_data(right.id).0, Some(4));
        assert_eq!(eg.analysis_data(negative.id).0, Some(-4));
    }

    #[test]
    fn shifts_with_undefined_results_are_not_constants() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        for src in [
            "(shl 1 64)",
            "(shr 1 64)",
            "(shl 1 (sub 0 1))",
            "(shr 1 (sub 0 1))",
            "(shl 4611686018427387904 2)",
        ] {
            let expr = add(&mut eg, src);
            assert_eq!(eg.analysis_data(expr.id).0, None, "{src}");
        }
    }
}
