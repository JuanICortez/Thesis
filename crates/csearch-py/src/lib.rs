mod codebase;
mod errors;
mod offsets;

use pyo3::prelude::*;

/// The native half of the `csearch` package.
#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", "0.1.0")?;
    m.add_class::<codebase::PyCodeBase>()?;
    errors::register(m)
}
