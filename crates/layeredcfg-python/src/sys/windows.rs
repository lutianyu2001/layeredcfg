//! Windows: the system's text is UTF-16, which a Python str holds as it is, lone surrogates too; a path as bytes is
//! UTF-8, as os.fsdecode reads it there (surrogatepass).

use std::ffi::{OsStr, OsString};

use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

pub(crate) fn to_python<'py>(py: Python<'py>, text: &OsStr) -> PyResult<Bound<'py, PyAny>> {
    text.into_bound_py_any(py)
}

pub(crate) fn from_python(text: &Bound<'_, PyAny>) -> PyResult<OsString> {
    if text.is_instance_of::<PyBytes>() {
        return text.call_method1("decode", ("utf-8", "surrogatepass"))?.extract(); // a path as bytes
    }
    text.extract()
}
