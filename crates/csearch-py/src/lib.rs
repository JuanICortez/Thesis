mod codebase;
mod errors;
mod offsets;
mod pattern;
mod rules;
mod search;
mod stack;

use pyo3::prelude::*;

/// The native half of the `csearch` package.
#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", "0.1.0")?;
    m.add_class::<codebase::PyCodeBase>()?;
    m.add_class::<pattern::PyCompiledPattern>()?;
    m.add_class::<rules::PySaturationReport>()?;
    m.add_class::<search::PyMatch>()?;
    m.add_class::<search::PyStatementMatch>()?;
    m.add_function(wrap_pyfunction!(pattern::py_compile_expr_pattern, m)?)?;
    m.add_function(wrap_pyfunction!(pattern::py_compile_stmts_pattern, m)?)?;
    errors::register(m)
}
