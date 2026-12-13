use csearch_core::codebase::{RuleError, SaturateError, SearchError};
use csearch_core::pattern::PatternError;
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

create_exception!(csearch, CSearchError, PyException, "Base class of every csearch error.");
create_exception!(csearch, PatternError_, CSearchError, "A C fragment could not be compiled to a pattern.");
create_exception!(csearch, RuleError_, CSearchError, "A rewrite rule could not be loaded.");
create_exception!(csearch, SearchError_, CSearchError, "A search could not run.");
create_exception!(csearch, SaturateError_, CSearchError, "A saturation could not run to a report.");

/// Registers the exception classes under their public names.
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("CSearchError", py.get_type::<CSearchError>())?;
    m.add("PatternError", py.get_type::<PatternError_>())?;
    m.add("RuleError", py.get_type::<RuleError_>())?;
    m.add("SearchError", py.get_type::<SearchError_>())?;
    m.add("SaturateError", py.get_type::<SaturateError_>())?;
    Ok(())
}

pub fn pattern(error: PatternError) -> PyErr {
    PatternError_::new_err(error.to_string())
}

pub fn rule(error: RuleError) -> PyErr {
    RuleError_::new_err(error.to_string())
}

pub fn search(error: SearchError) -> PyErr {
    SearchError_::new_err(match error {
        SearchError::Pattern(message) => message,
        SearchError::Unusable => "an earlier saturation was abandoned".to_string(),
    })
}

pub fn saturate(error: SaturateError) -> PyErr {
    SaturateError_::new_err(error.to_string())
}
