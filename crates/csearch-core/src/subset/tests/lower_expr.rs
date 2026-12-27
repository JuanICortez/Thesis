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
    let source = expression("~x");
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

/// The printed S-expression of `re` with every slot name replaced by `$`.
fn shape(re: &RecExpr<CSubset>) -> String {
    let text = re.to_string();
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '$' {
            while chars.peek().is_some_and(|n| n.is_alphanumeric() || *n == '_') {
                chars.next();
            }
        }
    }
    out
}

#[test]
fn a_dereference_lowers_to_deref_of_its_operand() {
    let (re, _) = lowered("*x");
    assert!(matches!(re.node, CSubset::Deref(_)));
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
}

#[test]
fn an_address_lowers_to_addr_of_a_variable() {
    let (re, _) = lowered("&x");
    assert!(matches!(re.node, CSubset::Addr(_)));
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
}

#[test]
fn a_store_through_a_pointer_has_a_deref_on_the_left() {
    let (re, _) = lowered_fn("void f(int *a) { *(a + 1) = 2; }");
    let store = &body(&re).children[0];
    assert!(matches!(store.node, CSubset::Assign(..)));
    assert_eq!(shape(store), "(assign (deref (add (var $) 1)) 2)");
}

#[test]
fn deref_and_addr_parse_as_patterns() {
    let pattern = slotted_egraphs::Pattern::<CSubset>::parse("(deref (addr ?a))");
    assert!(pattern.is_ok(), "{pattern:?}");
}

#[test]
fn a_negation_lowers_to_neg_of_its_operand() {
    let (re, _) = lowered("-x");
    assert!(matches!(re.node, CSubset::Neg(_)));
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
}

#[test]
fn a_logical_not_lowers_to_not_of_its_operand() {
    let (re, _) = lowered("!x");
    assert!(matches!(re.node, CSubset::Not(_)));
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
}

#[test]
fn a_ternary_lowers_to_ternary_of_its_three_parts_in_order() {
    let (re, _) = lowered("c ? 1 : 2");
    assert!(matches!(re.node, CSubset::Ternary(..)));
    assert!(matches!(re.children[0].node, CSubset::Var(_)));
    assert!(matches!(re.children[1].node, CSubset::Num(1)));
    assert!(matches!(re.children[2].node, CSubset::Num(2)));
}
