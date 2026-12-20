//! Linux, macOS and the other Unix systems: the system's text is bytes, and those that are not UTF-8 are surrogates in
//! Python (surrogateescape).

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use pyo3::prelude::*;
use pyo3::types::PyBytes;

pub(crate) fn to_python<'py>(py: Python<'py>, text: &OsStr) -> PyResult<Bound<'py, PyAny>> {
    PyBytes::new(py, text.as_bytes()).call_method1("decode", ("utf-8", "surrogateescape"))
}

pub(crate) fn from_python(text: &Bound<'_, PyAny>) -> PyResult<OsString> {
    if text.is_instance_of::<PyBytes>() {
        return Ok(OsString::from_vec(text.extract()?)); // a path as bytes
    }
    let bytes = text.call_method1("encode", ("utf-8", "surrogateescape"))?;
    Ok(OsString::from_vec(bytes.extract()?))
}
