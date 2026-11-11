//! Function definitions and top-level items.

use super::{first_function, lower};
use crate::cast::*;

#[test]
fn pointer_parameters_lower() {
    let unit = lower("int f(int *x, int y) { return y; }");
    let params: Vec<_> = first_function(&unit)
        .params
        .iter()
        .map(|p| p.0.clone())
        .collect();
    assert_eq!(params, ["x", "y"]);
}

/// Globals, typedefs and preprocessor directives used to be dropped
/// without a trace, which was the one place stage 1 broke its own
/// no-silent-drops contract. They are now reported.
#[test]
fn top_level_constructs_are_reported_not_dropped() {
    let src = "int g = 1;\ntypedef int myint;\nstruct S { int x; };\nint f(void) { return 1; }";
    let unit = lower(src);

    let kinds: Vec<_> = unit
        .items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::Function(function) => format!("fn {}", function.name.0),
            ItemKind::Unsupported { kind } => kind.clone(),
        })
        .collect();
    assert_eq!(kinds, ["Decl", "Typedef", "Decl", "fn f"]);

    // And the diagnostics walker sees them, with spans that slice back.
    let reported: Vec<_> = collect_unsupported(&unit)
        .iter()
        .map(|u| u.span.slice(src))
        .collect();
    // treecparser's span for a bare `struct` declaration stops before the
    // `;` the other two include.
    assert_eq!(
        reported,
        ["int g = 1;", "typedef int myint;", "struct S { int x; }"]
    );
}

/// A function definition stage 1 cannot name — here, an unnamed parameter —
/// is an unsupported item rather than a missing one. Lowering it with the
/// wrong arity would be the worse answer.
#[test]
fn unnameable_function_definitions_are_unsupported_items() {
    let unit = lower("void f(int) { }");
    assert_eq!(unit.functions().count(), 0);
    assert!(matches!(
        &unit.items[0].kind,
        ItemKind::Unsupported { kind } if kind == "FuncDef"
    ));
}

#[test]
fn functions_skips_unsupported_items_in_source_order() {
    let unit = lower("typedef int a; int f(void) { } typedef int b; int g(void) { }");
    let names: Vec<_> = unit.functions().map(|f| f.name.0.clone()).collect();
    assert_eq!(names, ["f", "g"]);
}

/// The stage-1 contract: total, and never panics.
#[test]
fn lowering_never_panics_on_awkward_input() {
    let sources = [
        "",
        "int;",
        "void f(int) { }",
        "int (*f(void))(int) { }",
        "struct S { int x; }; int g(struct S *s) { return s->x; }",
        "typedef int myint; myint h(void) { myint v = 1; return v; }",
        "#define M 1\nint i(void) { return M; }",
        "int j(void) { int *p, **q, a[3]; p = &a[0]; return **q; }",
        "int k(void) { switch (1) { case 1: break; default: ; } return 0; }",
        "int l(void) { f->cb(1); (*g)(2); return 0; }",
        "int m(void) { if (1) ; else ; return 0; }",
        "int n(void) { if (1) return 1; else if (2) return 2; }",
        "int o(void) { if (1) { if (2) { } else { } } return 0; }",
        "int broken(void) { int a = ; return",
        "int also_broken(void) { if (1) { } else",
    ];
    for src in sources {
        let unit = lower(src);
        // Exercising the walker too — it must not panic either.
        let _ = collect_unsupported(&unit);
    }
}

#[test]
fn a_gnu_asm_label_on_a_global_is_a_sibling_item() {
    let unit = lower("int f(int) __asm__(\"f\");");
    let kinds: Vec<_> = unit
        .items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::Unsupported { kind } => kind.as_str(),
            ItemKind::Function(_) => "fn",
        })
        .collect();

    assert_eq!(kinds, ["Decl", "gnu_asm_expression"]);
}

/// A broken parameter changes the arity, so the function cannot be named
/// and becomes an unsupported item, like an unnamed parameter does.
#[test]
fn a_broken_parameter_makes_the_function_an_unsupported_item() {
    let unit = lower("int f(int x, @@) { return x; }");

    assert_eq!(unit.functions().count(), 0);
    assert!(matches!(
        &unit.items[0].kind,
        ItemKind::Unsupported { kind } if kind == "FuncDef"
    ));
}

#[test]
fn a_broken_item_does_not_take_its_neighbours() {
    let unit = lower("int g(int x) { return x; } int f(void) { int a = ; return");

    assert_eq!(unit.functions().count(), 1);
    assert_eq!(first_function(&unit).name.0, "g");
    assert!(matches!(
        &unit.items[1].kind,
        ItemKind::Unsupported { kind } if kind == "ERROR"
    ));
}
