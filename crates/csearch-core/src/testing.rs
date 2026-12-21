//! Shared test fixtures for the front half of the pipeline.
use std::collections::HashMap;

use crate::cast::{collect_unsupported, TranslationUnit};
use crate::translate::build_translation_unit;

/// Translates `src` to a CAst with no rewriting.
pub fn lower(src: &str) -> TranslationUnit {
    build_translation_unit(src)
}

/// How many `Unsupported` nodes of each kind the tree holds.
pub fn unsupported_counts(unit: &TranslationUnit) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for found in collect_unsupported(unit) {
        *counts.entry(found.kind).or_insert(0) += 1;
    }
    counts
}

/// The `(name, C source)` pairs of `tests/golden/cases.txt`.
pub fn golden_cases() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in include_str!("../tests/golden/cases.txt").lines() {
        if let Some(name) = line.strip_prefix("//// ") {
            out.push((name.to_string(), String::new()));
        } else if let Some((_, source)) = out.last_mut() {
            source.push_str(line);
            source.push('\n');
        }
    }
    out
}

/// Input for the contract properties, with at least one case per planned pass.
///
/// Deliberately includes trees that already hold `Unsupported` nodes:
/// `normalize` runs before stage 3 rejects anything, so every pass has to
/// tolerate them rather than assume a fully-modelled tree.
pub const CORPUS: &[&str] = &[
    "",
    "int f(void) { return 1; }",
    "int f(int a, int b) { int c = a + b; c = g(c, 1); return c; }",
    // several declarators in one declaration
    "int f(void) { int a, b = 2; return b; }",
    // desugar_compound_assign — including the aliasing trap
    "int f(void) { int a = 0; a += 1; return a; }",
    "int f(int *arr) { int i = 0; arr[i++] += 1; return i; }",
    // desugar_incdec, in statement and in value position
    "int f(void) { int i = 0; i++; return i; }",
    "int f(void) { int i = 0; int j = i++; return j; }",
    // for_to_while — the second case is the `continue` trap
    "int f(void) { for (int i = 0; i < 10; i++) { g(i); } return 0; }",
    "int f(int n) { do { n--; } while (n); return n; }",
    // do_while_to_while — the `continue` trap and the name-capture trap
    "int f(int n) { do { if (n) { continue; } g(n); } while (0); return 0; }",
    "int f(int x) { do { int x = g(); h(x); } while (x); return 0; }",
    "int f(void) { for (int i = 0; i < 10; i++) { if (i) continue; g(i); } return 0; }",
    // declarations: one after a statement, sibling blocks that reuse a name,
    // and an uninitialized one inside a loop
    "int f(void) { g(); int a = h(); return a; }",
    "int f(void) { { int a = 1; g(a); } { int a = 2; g(a); } return 0; }",
    "int f(int n) { while (n) { int a; a = g(n); n = n - a; } return n; }",
    // `if` and `while`, now that stage 1 models both: a declaration inside a
    // branch or a loop body.
    "int f(int n) { if (n) { int a = g(n); return a; } else { return 0; } }",
    "int f(int n) { while (n) { if (n < 2) { break; } n = n - 1; } return n; }",
    // `for_to_while`'s output shape, written by hand: the pass has a target
    // node now, but its input is still `Unsupported`, so nothing produces this.
    "int f(void) { int i = 0; while (i < 10) { g(i); i = i + 1; } return 0; }",
    // flatten_blocks — the second case is the shadowing trap
    "int f(void) { { int a = 1; { return a; } } }",
    "int f(void) { { int a = 1; g(a); } { int a = 2; g(a); } return 0; }",
    // fold_constants — partial folding, the declined cases, folding in a condition
    "int f(int a) { return a + (1 + 2) * 3; }",
    "int f(int a) { return 1 / 0; }",
    "int f(int a) { return 9223372036854775807 + 1; }",
    "int f(int n) { while (n < 2 * 5) { g(1 + 2); n = n + 1; } return 0; }",
    // Top-level constructs stage 1 does not model.
    "typedef int myint; int g = 1; int f(void) { return 1; }",
];
