use slotted_egraphs::{Analysis, EGraph, SmallHashSet};

use super::span::Span;
use crate::lang::CSubset;

/// The literal value and the source spans of each e-class.
#[derive(Default, Clone)]
pub struct CAnalysis;

impl Analysis<CSubset> for CAnalysis {
    type Data = (Option<i64>, SmallHashSet<Span>);

    fn make(_eg: &EGraph<CSubset, Self>, enode: &CSubset) -> Self::Data {
        let const_data = match enode {
            CSubset::Num(n) => Some(*n),
            _ => None,
        };
        (const_data, SmallHashSet::default())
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
}

#[cfg(test)]
mod tests {
    use slotted_egraphs::RecExpr;

    use super::*;

    fn constant_of(text: &str) -> Option<i64> {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let id = eg.add_expr(RecExpr::<CSubset>::parse(text).unwrap());
        eg.analysis_data(id.id).0
    }

    #[test]
    fn literals_are_known() {
        assert_eq!(constant_of("5"), Some(5));
    }

    #[test]
    fn arithmetic_is_not_evaluated_by_the_analysis() {
        assert_eq!(constant_of("(add 1 1)"), None);
        assert_eq!(constant_of("(mul (add 1 1) 3)"), None);
    }

    #[test]
    fn comparisons_are_not_constants() {
        assert_eq!(constant_of("(lt 1 2)"), None);
    }

    #[test]
    fn a_literal_is_not_unioned_with_a_sum_of_the_same_value() {
        let mut eg = EGraph::<CSubset, CAnalysis>::new(CAnalysis::default());
        let sum = eg.add_expr(RecExpr::<CSubset>::parse("(add 1 1)").unwrap());
        let two = eg.add_expr(RecExpr::<CSubset>::parse("2").unwrap());
        assert!(!eg.eq(&sum, &two));
    }
}
