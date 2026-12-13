use csearch_core::analysis::CAnalysis;
use csearch_core::normalize::normalize;
use csearch_core::subset::lower_translation_unit;
use csearch_core::translate::build_translation_unit;
use std::path::PathBuf;

use pyo3::prelude::*;
use pyo3::types::PyList;

use crate::errors;
use crate::offsets::CharOffsets;
use crate::rules::{self, PySaturationReport};
use crate::stack::on_large_stack;
use crate::search::{self, PyMatch, PyStatementMatch};

/// A C source loaded into an e-graph, ready for rules and searches; usable only on its creating thread.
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
        let owned = src.to_string();
        let unit = on_large_stack(move || lower_translation_unit(&normalize(build_translation_unit(&owned))));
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

    /// Finds every e-class holding a node that matches the S-expression `pattern`.
    fn search_expr(&self, pattern: &str) -> PyResult<Vec<PyMatch>> {
        search::expr(self, pattern)
    }

    /// Finds every body whose whole statement order matches the pattern `items`.
    fn search_statements(&self, items: Vec<String>) -> PyResult<Vec<PyStatementMatch>> {
        search::statements(self, &items)
    }

    /// Adds rules given as a list of dicts with `RuleSpec` fields, all or none.
    fn add_rules(&mut self, rules: &Bound<'_, PyList>) -> PyResult<()> {
        rules::add_rules(self, rules)
    }

    /// Adds the rules of a JSON array of rule objects, all or none.
    fn add_rules_json(&mut self, text: &str) -> PyResult<()> {
        self.inner.add_rules_json(text).map_err(errors::rule)
    }

    /// Reads the JSON file at `path` and adds its rules.
    fn add_rules_file(&mut self, path: PathBuf) -> PyResult<()> {
        self.inner.add_rules_file(&path).map_err(errors::rule)
    }

    /// Saturates the e-graph with the rules added so far.
    #[pyo3(signature = (node_limit = 100_000, iter_limit = 30, time_limit = 60.0))]
    fn saturate(&mut self, node_limit: usize, iter_limit: usize, time_limit: f64) -> PyResult<PySaturationReport> {
        rules::saturate(self, node_limit, iter_limit, time_limit)
    }
}
