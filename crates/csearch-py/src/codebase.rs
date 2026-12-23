use csearch_core::pipeline::lower_source;
use std::path::PathBuf;

use pyo3::prelude::*;
use pyo3::types::PyList;

use crate::errors;
use crate::offsets::CharOffsets;
use crate::rules::{self, PySaturationReport};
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
    fn from_source(src: &str) -> PyCodeBase {
        let unit = lower_source(src);
        PyCodeBase {
            inner: csearch_core::codebase::CodeBase::load(unit),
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

    /// The (name, construct, byte offset in the original source) of every item left out of the e-graph.
    #[getter]
    fn skipped(&self) -> Vec<(Option<String>, String, usize)> {
        self.inner
            .skipped
            .iter()
            .map(|s| (s.name.as_ref().map(|n| n.0.clone()), s.error.kind.clone(), s.error.span.start))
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
