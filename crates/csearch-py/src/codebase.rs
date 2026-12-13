use csearch_core::analysis::CAnalysis;
use csearch_core::normalize::normalize;
use csearch_core::subset::lower_translation_unit;
use csearch_core::translate::build_translation_unit;
use pyo3::prelude::*;

use crate::offsets::CharOffsets;

/// A C source loaded into an e-graph, ready for rules and searches.
#[pyclass(name = "CodeBase", unsendable)]
pub struct PyCodeBase {
    pub(crate) inner: csearch_core::codebase::CodeBase,
    pub(crate) offsets: CharOffsets,
}

#[pymethods]
impl PyCodeBase {
    /// Runs stages 1–3 on `src` and loads the result.
    #[staticmethod]
    #[pyo3(signature = (src, materialize_constants = false))]
    fn from_source(src: &str, materialize_constants: bool) -> PyCodeBase {
        let unit = lower_translation_unit(&normalize(build_translation_unit(src)));
        PyCodeBase {
            inner: csearch_core::codebase::CodeBase::load_with(unit, CAnalysis { materialize_constants }),
            offsets: CharOffsets::new(src),
        }
    }

    /// Functions that lowered.
    #[getter]
    fn lowered(&self) -> usize {
        self.inner.lowered
    }

    /// Function definitions seen, whether or not they lowered.
    #[getter]
    fn seen(&self) -> usize {
        self.inner.seen
    }

    /// The (name, error text) of every item left out of the e-graph.
    #[getter]
    fn skipped(&self) -> Vec<(Option<String>, String)> {
        self.inner
            .skipped
            .iter()
            .map(|s| (s.name.as_ref().map(|n| n.0.clone()), format!("{:?}", s.error)))
            .collect()
    }

    /// The number of rules added so far.
    #[getter]
    fn rule_count(&self) -> usize {
        self.inner.rule_count()
    }
}
