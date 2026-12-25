use super::*;

fn slot(compiled: &CompiledPattern, name: &str) -> String {
    compiled
        .binders
        .iter()
        .find(|(_, identifier)| identifier == name)
        .map(|(slot, _)| slot.clone())
        .unwrap_or_else(|| panic!("no binder for {name}: {:?}", compiled.binders))
}

fn expr(fragment: &str) -> CompiledPattern {
    compile_expr_pattern(fragment).expect(fragment)
}

#[test]
fn two_distinct_identifiers_give_an_add_of_two_slots() {
    let compiled = expr("__w0 + __w1");
    let (s0, s1) = (slot(&compiled, "__w0"), slot(&compiled, "__w1"));
    assert_ne!(s0, s1);
    assert_eq!(compiled.items, [format!("(add (var {s0}) (var {s1}))")]);
}

#[test]
fn a_repeated_identifier_gives_the_same_slot_twice() {
    let compiled = expr("__w0 + __w0");
    let s = slot(&compiled, "__w0");
    assert_eq!(compiled.items, [format!("(add (var {s}) (var {s}))")]);
    assert_eq!(compiled.binders.len(), 1);
}

#[test]
fn a_ground_expression_is_folded_like_the_source() {
    let sum = expr("1 + 1");
    assert_eq!(sum.items, ["2"]);
    assert!(sum.binders.is_empty());
}

#[test]
fn a_fragment_cannot_escape_the_wrapper() {
    assert!(compile_expr_pattern("1; } int g() { return 2").is_err());
    assert!(compile_expr_pattern("1; } int __pat() { return 2").is_err());
}

#[test]
fn invalid_c_is_an_error_not_a_panic() {
    assert!(compile_expr_pattern("+ + (").is_err());
    assert!(compile_expr_pattern("").is_err());
}

#[test]
fn an_overflowing_literal_is_an_error() {
    let result = compile_expr_pattern("99999999999999999999");
    assert!(matches!(result, Err(PatternError::Unlowerable(_))), "{result:?}");
}

fn stmts(fragment: &str) -> CompiledPattern {
    compile_stmts_pattern(fragment).expect(fragment)
}

#[test]
fn statements_come_back_in_order_with_the_marker() {
    let compiled = stmts("__a = __w0; __ellipsis(); return __a;");
    let (a, w) = (slot(&compiled, "__a"), slot(&compiled, "__w0"));
    assert_eq!(
        compiled.items,
        [
            format!("(assign (var {a}) (var {w}))"),
            "(call __ellipsis)".to_string(),
            format!("(return (var {a}))"),
        ]
    );
    assert!(compiled.items.iter().all(|item| !item.contains('<')));
}

#[test]
fn compound_assignment_matches_its_expansion() {
    let generic = |fragment: &str| {
        let compiled = stmts(fragment);
        let s = slot(&compiled, "__w0");
        compiled.items.iter().map(|item| item.replace(&s, "S")).collect::<Vec<_>>()
    };
    assert_eq!(generic("__w0 += 1;"), generic("__w0 = __w0 + 1;"));
}

#[test]
fn a_postfix_increment_is_one_statement() {
    assert_eq!(stmts("__w0++;").items.len(), 1);
}

#[test]
fn adjacent_markers_are_two_items() {
    assert_eq!(stmts("__w0++; __ellipsis(); __ellipsis();").items.len(), 3);
}

/// Compiles `fragment` and returns its items with the slots of `__w0` and `__a` named `W` and `A`.
fn named(fragment: &str) -> Vec<String> {
    let compiled = stmts(fragment);
    let mut items = compiled.items.clone();
    for (identifier, name) in [("__w0", "W"), ("__a", "A")] {
        if let Some((slot, _)) = compiled.binders.iter().find(|(_, id)| id == identifier) {
            items = items.into_iter().map(|item| item.replace(slot, name)).collect();
        }
    }
    items
}

#[test]
fn an_if_without_else_has_an_empty_else_body() {
    assert_eq!(
        named("if (__w0) { __a = 1; }"),
        ["(if (var W) (body (assign (var A) 1)) (body))"]
    );
}

#[test]
fn an_if_with_else_keeps_both_bodies_and_the_marker() {
    assert_eq!(
        named("if (__w0) { __a = 1; } else { __ellipsis(); }"),
        ["(if (var W) (body (assign (var A) 1)) (body (call __ellipsis)))"]
    );
}

#[test]
fn markers_around_a_statement_stay_inside_the_body() {
    assert_eq!(
        named("if (__w0) { __ellipsis(); __a = 1; __ellipsis(); }"),
        ["(if (var W) (body (call __ellipsis) (assign (var A) 1) (call __ellipsis)) (body))"]
    );
}

#[test]
fn a_body_of_only_the_marker_is_one_item() {
    assert_eq!(
        named("if (__w0) { __ellipsis(); }"),
        ["(if (var W) (body (call __ellipsis)) (body))"]
    );
}

#[test]
fn a_while_shares_its_slot_between_condition_and_body() {
    assert_eq!(
        named("while (__w0) { __w0--; }"),
        ["(while (var W) (body (assign (var W) (sub (var W) 1))))"]
    );
}

#[test]
fn an_if_inside_a_while_nests() {
    let items = named("while (__w0) { if (__a) { __w0--; } }");
    assert_eq!(items.len(), 1);
    assert!(items[0].starts_with("(while "), "{items:?}");
    assert!(items[0].contains("(if (var "), "{items:?}");
}

#[test]
fn a_for_gives_its_init_then_a_while() {
    let items = named("for (int i = 0; i < 4; i++) { __a = i; }");
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(items[0].starts_with("(assign "), "{items:?}");
    assert!(items[1].starts_with("(while "), "{items:?}");
}

#[test]
fn no_item_carries_order_edges() {
    for fragment in [
        "if (__w0) { __a = 1; }",
        "if (__w0) { __a = 1; __w0 = 2; } else { __ellipsis(); }",
        "while (__w0) { __w0--; __a = 1; }",
        "for (int i = 0; i < 4; i++) { __a = i; }",
    ] {
        for item in named(fragment) {
            assert!(!item.contains(" < "), "{fragment}: {item}");
            assert!(!item.split([' ', ')']).any(|word| word == "body"), "{fragment}: {item}");
        }
    }
}

#[test]
fn a_bare_block_is_still_rejected() {
    let result = compile_stmts_pattern("{ __a = 1; }");
    assert!(matches!(result, Err(PatternError::Unlowerable(_))), "{result:?}");
}

#[test]
fn a_statement_fragment_cannot_escape_the_wrapper() {
    assert!(compile_stmts_pattern("__w0 = 1; } int g() { return 2;").is_err());
}

#[test]
fn a_missing_paren_is_a_syntax_error() {
    let result = compile_expr_pattern("(1");
    assert!(matches!(result, Err(PatternError::Syntax(_))), "{result:?}");
}

#[test]
fn a_stray_keyword_is_a_syntax_error() {
    let result = compile_stmts_pattern("x = 1; else");
    assert!(matches!(result, Err(PatternError::Syntax(_))), "{result:?}");
}

#[test]
fn an_unlowerable_expression_reports_offsets_inside_the_fragment() {
    match compile_expr_pattern("x = 1") {
        Err(PatternError::Unlowerable(message)) => assert!(message.contains("0..5"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unlowerable_statement_reports_offsets_inside_the_fragment() {
    match compile_stmts_pattern("__w0 = 1; goto done;") {
        Err(PatternError::Unlowerable(message)) => assert!(message.contains("10..20"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_compound_assignment_pattern_equals_its_expansion() {
    let by_name = |pattern: CompiledPattern| -> Vec<String> {
        let binders = pattern.binders;
        pattern
            .items
            .into_iter()
            .map(|item| binders.iter().fold(item, |item, (slot, name)| item.replace(slot, name)))
            .collect()
    };
    assert_eq!(by_name(stmts("a += 1;")), by_name(stmts("a = a + 1;")));
}

#[test]
fn an_error_after_a_rewritten_statement_reports_fragment_offsets() {
    match compile_stmts_pattern("a += 1; goto done;") {
        Err(PatternError::Unlowerable(message)) => assert!(message.contains("8..18"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_call_with_a_string_compiles_to_call_and_str() {
    assert_eq!(expr(r#"printf("a b")"#).items, [r#"(call printf (str "a b"))"#]);
}

#[test]
fn an_unterminated_string_is_a_pattern_error() {
    assert!(compile_expr_pattern("printf(\"abc)").is_err());
}

#[test]
fn a_dereference_compiles_to_deref_of_its_operand() {
    let compiled = expr("*__w0");
    assert_eq!(compiled.items, [format!("(deref (var {}))", slot(&compiled, "__w0"))]);
}

#[test]
fn stores_and_address_arguments_compile() {
    let store = stmts("*__w0 = 1;");
    assert_eq!(store.items, [format!("(assign (deref (var {})) 1)", slot(&store, "__w0"))]);
    let call = stmts("scanf(\"%d\", &__w0);");
    let s = slot(&call, "__w0");
    assert_eq!(call.items, [format!("(call scanf (str %d) (addr (var {s})))")]);
}

#[test]
fn an_index_compiles_like_its_pointer_arithmetic() {
    let shape = |fragment: &str| {
        let compiled = expr(fragment);
        let mut item = compiled.items[0].clone();
        for (slot, identifier) in &compiled.binders {
            item = item.replace(slot, identifier);
        }
        item
    };
    assert_eq!(shape("__a[__w0]"), shape("*(__a + __w0)"));
}
