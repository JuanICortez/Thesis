use super::*;

#[test]
fn the_same_name_is_one_slot_and_different_names_differ() {
    let (same, _) = lowered("x + x");
    assert_eq!(slot_of(&same.children[0]), slot_of(&same.children[1]));

    let (different, _) = lowered("x + y");
    assert_ne!(
        slot_of(&different.children[0]),
        slot_of(&different.children[1])
    );
}

#[test]
fn a_binary_op_has_its_operands_as_children() {
    let (re, _) = lowered("x + 1");
    assert!(matches!(re.node, CSubset::Add(..)));
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
    assert!(matches!(re.children[1].node, CSubset::Num(1)));
}

#[test]
fn every_operator_maps_to_its_node() {
    let cases: [(&str, fn(&CSubset) -> bool); 13] = [
        ("x + y", |n| matches!(n, CSubset::Add(..))),
        ("x - y", |n| matches!(n, CSubset::Sub(..))),
        ("x * y", |n| matches!(n, CSubset::Mul(..))),
        ("x / y", |n| matches!(n, CSubset::Div(..))),
        ("x % y", |n| matches!(n, CSubset::Mod(..))),
        ("x << y", |n| matches!(n, CSubset::Shl(..))),
        ("x >> y", |n| matches!(n, CSubset::Shr(..))),
        ("x == y", |n| matches!(n, CSubset::Eq(..))),
        ("x < y", |n| matches!(n, CSubset::Lt(..))),
        ("x > y", |n| matches!(n, CSubset::Gt(..))),
        ("x <= y", |n| matches!(n, CSubset::Le(..))),
        ("x >= y", |n| matches!(n, CSubset::Ge(..))),
        ("x != y", |n| matches!(n, CSubset::Ne(..))),
    ];
    for (src, is_expected) in cases {
        let (re, _) = lowered(src);
        assert!(is_expected(&re.node), "{src} lowered to {:?}", re.node);
    }
}

#[test]
fn a_call_keeps_its_callee_and_argument_order() {
    let (re, _) = lowered("g(x, 1)");
    assert!(matches!(&re.node, CSubset::Call(callee, _) if *callee == Symbol::from("g")));
    assert_eq!(re.children.len(), 2);
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
    assert!(matches!(re.children[1].node, CSubset::Num(1)));
}

#[test]
fn a_string_literal_is_a_str_node() {
    // Stage 1 does not model string constants yet, so the expression is built by hand.
    let literal = Expression {
        kind: ExprKind::String("hi".to_string()),
        span: Span::new(3, 7),
    };
    let (re, tree) = lower_expression(&literal, &mut Names::new()).unwrap();
    assert!(matches!(&re.node, CSubset::Str(s) if *s == Symbol::from("hi")));
    assert_eq!(tree.span, literal.span);
}

#[test]
fn an_unsupported_expression_is_an_error_with_its_kind_and_span() {
    let source = expression("x ? 1 : 0");
    let err = lower_expression(&source, &mut Names::new()).unwrap_err();
    assert_eq!(err.span, source.span);
    assert!(!err.kind.is_empty());
}

#[test]
fn the_span_tree_mirrors_the_expression() {
    let source = expression("g(x + 1, y)");
    let (re, tree) = lower_expression(&source, &mut Names::new()).unwrap();
    assert_same_shape(&re, &tree);
    assert_eq!(tree.span, source.span);
}
