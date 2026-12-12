use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use slotted_egraphs::{EGraph, Report, Runner};

use super::CodeBase;
use crate::analysis::CAnalysis;
use crate::lang::CSubset;

/// How far a saturation may go before it stops.
#[derive(Debug, Clone)]
pub struct SaturationLimits {
    pub node_limit: usize,
    pub iter_limit: usize,
    pub time_limit: Duration,
}

impl Default for SaturationLimits {
    fn default() -> Self {
        SaturationLimits {
            node_limit: 100_000,
            iter_limit: 30,
            time_limit: Duration::from_secs(60),
        }
    }
}

/// Why a saturation could not run to a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaturateError {
    /// A rule made two classes with different constants equal; holds the panic message.
    UnsoundRule(String),
    /// An earlier saturation was abandoned, so the e-graph is gone.
    Unusable,
}

impl std::fmt::Display for SaturateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaturateError::UnsoundRule(message) => {
                write!(
                    f,
                    "a rule is unsound (it equated different constants): {message}"
                )
            }
            SaturateError::Unusable => write!(f, "an earlier saturation was abandoned"),
        }
    }
}

impl CodeBase {
    /// Applies the added rules to the whole e-graph until saturation or a limit, and reports why it stopped.
    pub fn saturate(&mut self, limits: &SaturationLimits) -> Result<Report, SaturateError> {
        if !self.usable {
            return Err(SaturateError::Unusable);
        }
        let analysis = self.egraph.analysis.clone();
        let egraph = std::mem::replace(&mut self.egraph, EGraph::new(analysis));
        let mut runner = create_runner(egraph, limits);
        let rules = &self.rules;
        // An unsound rule makes `CAnalysis::merge` assert; the e-graph is lost with the panic.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let report = runner.run(rules);
            (report, runner.egraph)
        }));
        match outcome {
            Ok((report, egraph)) => {
                self.egraph = egraph;
                Ok(report)
            }
            Err(payload) => {
                self.usable = false;
                Err(SaturateError::UnsoundRule(panic_message(payload.as_ref())))
            }
        }
    }
}

/// Builds a runner over egraph that stops at the given limits.
fn create_runner(
    egraph: EGraph<CSubset, CAnalysis>,
    limits: &SaturationLimits,
) -> Runner<CSubset, CAnalysis> {
    Runner::<CSubset, CAnalysis>::new(egraph.analysis.clone())
        .with_egraph(egraph)
        .with_node_limit(limits.node_limit)
        .with_iter_limit(limits.iter_limit)
        .with_time_limit(limits.time_limit)
}

/// Extracts the text of a panic payload, which is a `&str` or a `String` for `panic!` and `assert!`.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown panic".to_string())
}
