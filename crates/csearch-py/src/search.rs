use pyo3::prelude::*;

use crate::codebase::PyCodeBase;
use crate::errors;

/// An expression match: every source span where the matched shape occurs, as character offsets.
#[pyclass(name = "Match", frozen, get_all)]
pub struct PyMatch {
    spans: Vec<(usize, usize)>,
}

/// A statement-sequence match: the character-offset spans of each pattern element's statement.
#[pyclass(name = "StatementMatch", frozen, get_all)]
pub struct PyStatementMatch {
    spans: Vec<Vec<(usize, usize)>>,
}

/// Finds every e-class holding a node that matches the S-expression `pattern`.
pub fn expr(code_base: &PyCodeBase, pattern: &str) -> PyResult<Vec<PyMatch>> {
    let matches = code_base.inner.search_expr(pattern).map_err(errors::search)?;
    Ok(matches
        .into_iter()
        .map(|m| PyMatch { spans: m.spans.into_iter().map(|s| code_base.offsets.span(s)).collect() })
        .collect())
}

/// Finds every body whose whole statement order matches the pattern `items`.
pub fn statements(code_base: &PyCodeBase, items: &[String]) -> PyResult<Vec<PyStatementMatch>> {
    let tokens: Vec<&str> = items.iter().map(String::as_str).collect();
    let matches = code_base.inner.search_statements(&tokens).map_err(errors::search)?;
    Ok(matches
        .into_iter()
        .map(|m| PyStatementMatch {
            spans: m
                .spans
                .into_iter()
                .map(|element| element.into_iter().map(|s| code_base.offsets.span(s)).collect())
                .collect(),
        })
        .collect())
}
