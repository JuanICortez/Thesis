//! The front half of the pipeline as one call, so no entry point can skip a stage.
use crate::cast::TranslationUnit;
use crate::fold::fold_constants;
use crate::normalize::normalize;
use crate::subset::{lower_translation_unit, LoweredUnit};
use crate::translate::build_translation_unit;

/// Translates `src` to a CAst, normalizes it and folds its constants.
pub fn prepare(src: &str) -> TranslationUnit {
    fold_constants(normalize(build_translation_unit(src)))
}

/// Runs [`prepare`] on `src` and lowers the result into the e-graph language.
pub fn lower_source(src: &str) -> LoweredUnit {
    lower_translation_unit(&prepare(src))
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
}
