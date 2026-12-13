use std::time::Duration;

use csearch_core::codebase::{Report, SaturationLimits, StopReason};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyList;

use crate::codebase::PyCodeBase;
use crate::errors;

/// What a saturation did and why it stopped.
#[pyclass(name = "SaturationReport", frozen, get_all)]
pub struct PySaturationReport {
    /// `saturated`, `iteration_limit`, `time_limit`, `node_limit`, or the text of any other reason.
    stop_reason: String,
    iterations: usize,
    nodes: usize,
    classes: usize,
    seconds: f64,
}

impl From<Report> for PySaturationReport {
    fn from(report: Report) -> Self {
        let stop_reason = match report.stop_reason {
            StopReason::Saturated => "saturated".to_string(),
            StopReason::IterationLimit => "iteration_limit".to_string(),
            StopReason::TimeLimit => "time_limit".to_string(),
            StopReason::NodeLimit => "node_limit".to_string(),
            StopReason::Other(text) => text,
        };
        PySaturationReport {
            stop_reason,
            iterations: report.iterations,
            nodes: report.egraph_nodes,
            classes: report.egraph_classes,
            seconds: report.total_time,
        }
    }
}

/// Adds the rules given as a list of dicts, by way of the JSON text the core already validates.
pub fn add_rules(code_base: &mut PyCodeBase, rules: &Bound<'_, PyList>) -> PyResult<()> {
    let text: String = rules.py().import("json")?.call_method1("dumps", (rules,))?.extract()?;
    code_base.inner.add_rules_json(&text).map_err(errors::rule)
}

/// Saturates with the given limits; a negative or non-finite `time_limit` is a `ValueError`.
pub fn saturate(
    code_base: &mut PyCodeBase,
    node_limit: usize,
    iter_limit: usize,
    time_limit: f64,
) -> PyResult<PySaturationReport> {
    let time_limit = Duration::try_from_secs_f64(time_limit)
        .map_err(|_| PyValueError::new_err(format!("time_limit must be a non-negative number of seconds, got {time_limit}")))?;
    let limits = SaturationLimits { node_limit, iter_limit, time_limit };
    code_base.inner.saturate(&limits).map(Into::into).map_err(errors::saturate)
}
