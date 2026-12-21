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

#[test]
fn compound_statements_are_rejected() {
    for fragment in [
        "if (__w0) { __w0 = 1; }",
        "while (__w0) { __w0--; }",
        "for (;;) { }",
    ] {
        let result = compile_stmts_pattern(fragment);
        assert!(
            matches!(&result, Err(PatternError::Compound(name)) if !name.is_empty()),
            "{fragment}: {result:?}"
        );
    }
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
