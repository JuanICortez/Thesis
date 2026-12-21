//! The front half of the pipeline as one call, so no entry point can skip a stage.
use crate::cast::TranslationUnit;
use crate::fold::fold_constants;
use crate::normalize::normalize;
use crate::source_rewrite::{rewrite_source, SpanMap};
use crate::subset::{lower_translation_unit, LoweredUnit};
use crate::translate::build_translation_unit;

/// Rewrites `src`, translates it to a CAst, normalizes it and folds its constants.
/// The unit's spans are in the rewritten text; the returned map takes them back to `src`.
pub fn prepare_mapped(src: &str) -> (TranslationUnit, SpanMap) {
    let rewritten = rewrite_source(src);
    let unit = fold_constants(normalize(build_translation_unit(&rewritten.text)));
    (unit, rewritten.map)
}

/// Runs [`prepare_mapped`] and drops the span map, for callers that do not report spans.
pub fn prepare(src: &str) -> TranslationUnit {
    prepare_mapped(src).0
}

/// Runs [`prepare_mapped`] on `src`, lowers the result into the e-graph language and takes its spans back to `src`.
pub fn lower_source(src: &str) -> LoweredUnit {
    let (unit, map) = prepare_mapped(src);
    let mut lowered = lower_translation_unit(&unit);
    lowered.remap_spans(&map);
    lowered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::dump;
    use crate::fold::fold_constants;
    use crate::normalize::normalize;
    use crate::translate::build_translation_unit;

    const SRC: &str = "int f(int n) { int i = 0; i += 1 + 1; return i; }";

    #[test]
    fn prepare_runs_translate_normalize_and_fold_in_order() {
        let expected = fold_constants(normalize(build_translation_unit(SRC)));
        assert_eq!(dump(&prepare(SRC)), dump(&expected));
    }

    #[test]
    fn prepare_folds_after_normalize_has_exposed_the_constant() {
        let dumped = dump(&prepare(SRC));
        assert!(dumped.contains("Int 2"), "{dumped}");
        assert!(!dumped.contains("CompoundAssign"), "{dumped}");
    }

    #[test]
    fn lower_source_lowers_the_prepared_unit() {
        let unit = lower_source(SRC);
        assert_eq!((unit.seen, unit.lowered), (1, 1));
    }

    const LOOP: &str = "int f(int n) { for (int i = 0; i < n; i++) { g(i); } return 0; }";

    fn first_match_texts(src: &str, pattern: &str) -> Vec<String> {
        let code_base = crate::codebase::CodeBase::load(lower_source(src));
        let matches = code_base.search_expr(pattern).unwrap();
        matches[0].spans.iter().map(|span| span.slice(src).to_string()).collect()
    }

    #[test]
    fn a_match_over_a_rewritten_for_loop_reports_the_original_condition() {
        assert_eq!(first_match_texts(LOOP, "(lt ?a ?b)"), ["i < n"]);
    }

    #[test]
    fn a_skipped_function_reports_an_original_span() {
        let src = "int f(int n) { for (int i = 0; i < n; i++) { g(i); } goto end; return 0; }";
        let unit = lower_source(src);
        assert_eq!(unit.skipped.len(), 1);
        assert_eq!(unit.skipped[0].error.span.slice(src), "goto end;");
    }

    #[test]
    fn source_with_a_syntax_error_keeps_original_spans() {
        let src = "int f(int n) { n += 1; return n; } int g( {";
        assert_eq!(first_match_texts(src, "(add ?a ?b)"), ["n += 1"]);
    }

    #[test]
    fn non_ascii_source_with_a_rewrite_maps_correctly() {
        let src = "int f(int a) { /* é */ a += 1; return a; }";
        assert_eq!(first_match_texts(src, "(add ?a ?b)"), ["a += 1"]);
    }
}
