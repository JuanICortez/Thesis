use csearch_core::pattern::{compile_expr_pattern, compile_stmts_pattern, CompiledPattern};
use pyo3::prelude::*;

use crate::errors;
use crate::stack::on_large_stack;

/// A C fragment compiled to printed S-expressions.
#[pyclass(name = "CompiledPattern", frozen, get_all)]
pub struct PyCompiledPattern {
    /// One item for an expression, one per top-level statement for a statement list.
    items: Vec<String>,
    /// Pairs of (printed slot, source identifier) for every identifier the fragment used.
    binders: Vec<(String, String)>,
}

impl From<CompiledPattern> for PyCompiledPattern {
    fn from(compiled: CompiledPattern) -> Self {
        PyCompiledPattern { items: compiled.items, binders: compiled.binders }
    }
}

/// Compiles the C expression `fragment` into one pattern item.
#[pyfunction(name = "compile_expr_pattern")]
pub fn py_compile_expr_pattern(fragment: &str) -> PyResult<PyCompiledPattern> {
    let fragment = fragment.to_string();
    on_large_stack(move || compile_expr_pattern(&fragment)).map(Into::into).map_err(errors::pattern)
}

/// Compiles the C statement list `fragment` into one pattern item per statement.
#[pyfunction(name = "compile_stmts_pattern")]
pub fn py_compile_stmts_pattern(fragment: &str) -> PyResult<PyCompiledPattern> {
    let fragment = fragment.to_string();
    on_large_stack(move || compile_stmts_pattern(&fragment)).map(Into::into).map_err(errors::pattern)
}
