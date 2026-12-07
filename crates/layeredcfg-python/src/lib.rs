//! The module layeredcfg._core: the Rust library as it is. layeredcfg/__init__.py makes the Python API of it
//! (attribute access, Python's exceptions and messages).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use layeredcfg::text::CharKind;
use layeredcfg::{Environment, ErrorKind, Options, Raw, Source, Value};
use pyo3::exceptions::{PyException, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString};
use pyo3::{IntoPyObjectExt, create_exception};

// A failure comes out as _core.Error(kind, key, raw, expected, message, entry, fragment, pass_failure, reason),
// which the Python layer turns into its own exceptions with their messages.
create_exception!(_core, Error, PyException);

fn kind_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::UnknownKey => "unknown_key",
        ErrorKind::InvalidValue => "invalid_value",
        ErrorKind::FileOnly => "file_only",
        ErrorKind::NotPersisted => "not_persisted",
        ErrorKind::BadDefaults => "bad_defaults",
        ErrorKind::BadUserFile => "bad_user_file",
        ErrorKind::Io => "io",
        ErrorKind::Pass => "pass",
    }
}

// Text to Python and back as os.environ has it: bytes that are not UTF-8 become surrogates and back (surrogateescape),
// so that such a value is reported as an invalid value instead of failing to convert.

fn to_python<'py>(py: Python<'py>, text: &[u8]) -> PyResult<Bound<'py, PyAny>> {
    PyBytes::new(py, text).call_method1("decode", ("utf-8", "surrogateescape"))
}

fn from_python(text: &Bound<'_, PyAny>) -> PyResult<OsString> {
    if text.is_instance_of::<PyBytes>() {
        return Ok(OsString::from_vec(text.extract()?)); // a path as bytes
    }
    let bytes = text.call_method1("encode", ("utf-8", "surrogateescape"))?;
    Ok(OsString::from_vec(bytes.extract()?))
}

fn path_to_python<'py>(py: Python<'py>, path: &Path) -> PyResult<Bound<'py, PyAny>> {
    py.import("pathlib")?.getattr("Path")?.call1((to_python(py, path.as_os_str().as_bytes())?,))
}

/// A path argument; "" is none.
fn path_from_python(text: &Bound<'_, PyAny>) -> PyResult<Option<PathBuf>> {
    let text = from_python(text)?;
    Ok((!text.is_empty()).then(|| PathBuf::from(text)))
}

fn value_to_python<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    match value {
        Value::Bool(b) => b.into_bound_py_any(py),
        Value::Int(i) => i.into_bound_py_any(py),
        Value::Float(d) => d.into_bound_py_any(py),
        Value::Str(s) => s.into_bound_py_any(py),
        Value::List(items) => items.into_bound_py_any(py),
    }
}

fn raw_to_python<'py>(py: Python<'py>, raw: &Raw) -> PyResult<Bound<'py, PyAny>> {
    match raw {
        Raw::Bool(b) => b.into_bound_py_any(py),
        Raw::Int(i) => i.into_bound_py_any(py),
        Raw::Float(d) => d.into_bound_py_any(py),
        Raw::Text(text) => to_python(py, text.as_bytes()),
        Raw::List(items) => items.into_bound_py_any(py),
    }
}

/// A value as the Python layer gives it: bool, int, float, str, or a list of str.
fn raw_from_python(value: &Bound<'_, PyAny>) -> PyResult<Raw> {
    Ok(if value.is_instance_of::<PyBool>() {
        Raw::Bool(value.extract()?)
    } else if value.is_instance_of::<PyInt>() {
        Raw::Int(value.extract()?)
    } else if value.is_instance_of::<PyFloat>() {
        Raw::Float(value.extract()?)
    } else if value.is_instance_of::<PyString>() {
        Raw::Text(from_python(value)?)
    } else {
        Raw::List(value.extract()?)
    })
}

fn error_to_python(py: Python<'_>, error: &layeredcfg::Error) -> PyErr {
    let raw = match error.raw() {
        Some(raw) => match raw_to_python(py, raw) {
            Ok(raw) => raw.unbind(),
            Err(failure) => return failure,
        },
        None => py.None(),
    };
    let expected = error.expected().map(layeredcfg::Type::name);
    let entry = match error.entry().map(|entry| to_python(py, entry.as_bytes())).transpose() {
        Ok(entry) => entry.map(Bound::unbind),
        Err(failure) => return failure,
    };
    Error::new_err((
        kind_name(error.kind()),
        error.key().to_owned(),
        raw,
        expected,
        error.message().to_owned(),
        entry,
        error.fragment().map(str::to_owned),
        error.pass_failure().map(layeredcfg::PassFailure::name),
        error.reason().map(str::to_owned),
    ))
}

/// The first exception the environment's `get` raised during a call into the core, which cannot carry it.
type Failure = Arc<Mutex<Option<PyErr>>>;

/// The environment as Python has it (os.environ.get).
fn python_environment(get: Py<PyAny>, failure: Failure) -> Environment {
    Environment::new(move |name| {
        Python::attach(|py| {
            let value = to_python(py, name.as_bytes()).and_then(|name| get.bind(py).call1((name,)));
            match value.and_then(|value| if value.is_none() { Ok(None) } else { from_python(&value).map(Some) }) {
                Ok(value) => value,
                Err(raised) => {
                    failure.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(raised);
                    None
                }
            }
        })
    })
}

/// A layer by its name, as `Source::name` gives it.
fn layer_from_name(name: &str) -> PyResult<Source> {
    let layers = [Source::Default, Source::User, Source::File, Source::Env, Source::Override];
    layers
        .into_iter()
        .find(|layer| layer.name() == name)
        .ok_or_else(|| PyValueError::new_err(format!("no such layer: {name}")))
}

#[pyclass(name = "State", module = "layeredcfg._core", frozen)]
struct State(layeredcfg::State);

#[pyclass(name = "Config", module = "layeredcfg._core")]
struct Config {
    core: layeredcfg::Config,
    failure: Failure,
}

/// A core call's result, or the exception the environment raised during it.
fn done<T>(py: Python<'_>, failure: &Failure, result: layeredcfg::Result<T>) -> PyResult<T> {
    if let Some(raised) = failure.lock().unwrap_or_else(PoisonError::into_inner).take() {
        return Err(raised);
    }
    result.map_err(|error| error_to_python(py, &error))
}

#[pymethods]
impl Config {
    #[new]
    #[pyo3(signature = (
        defaults, *, prefix = String::new(), user_files = Vec::new(), files = Vec::new(), write_file = None,
        root = None, file_only = BTreeSet::new(), persisted = BTreeSet::new(), secret = BTreeSet::new(),
        disabled = BTreeSet::new(), get = None, pass_program = None, pass_timeout = None,
        pass_references = true
    ))]
    // PyO3 takes the files as a list into a Vec.
    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    fn new(
        py: Python<'_>,
        defaults: &Bound<'_, PyAny>,
        prefix: String,
        user_files: Vec<Bound<'_, PyAny>>,
        files: Vec<Bound<'_, PyAny>>,
        write_file: Option<&Bound<'_, PyAny>>,
        root: Option<&Bound<'_, PyAny>>,
        file_only: BTreeSet<String>,
        persisted: BTreeSet<String>,
        secret: BTreeSet<String>,
        disabled: BTreeSet<String>,
        get: Option<Py<PyAny>>,
        pass_program: Option<&Bound<'_, PyAny>>,
        pass_timeout: Option<f64>,
        pass_references: bool,
    ) -> PyResult<Self> {
        let failure = Failure::default();
        let paths = |given: &[Bound<'_, PyAny>]| -> PyResult<Vec<PathBuf>> {
            given.iter().map(|file| from_python(file).map(PathBuf::from)).collect()
        };
        let mut options = Options {
            prefix,
            user_files: paths(&user_files)?,
            files: paths(&files)?,
            write_file: write_file.map(path_from_python).transpose()?.flatten(),
            root: root.map(path_from_python).transpose()?.flatten(),
            file_only,
            persisted,
            secret,
            disabled: disabled.iter().map(|name| layer_from_name(name)).collect::<PyResult<_>>()?,
            pass_references,
            ..Options::default()
        };
        if let Some(program) = pass_program {
            options.pass_program = from_python(program)?;
        }
        if let Some(seconds) = pass_timeout {
            options.pass_timeout = Duration::try_from_secs_f64(seconds)
                .map_err(|_| PyValueError::new_err(format!("not a number of seconds to wait for pass: {seconds}")))?;
        }
        // The environment as the caller's language has it (Python's os.environ), when given.
        if let Some(get) = get.filter(|get| !get.is_none(py)) {
            options.environment = python_environment(get, failure.clone());
        }
        let defaults = PathBuf::from(from_python(defaults)?);
        let core = done(py, &failure, layeredcfg::Config::load(defaults, options))?;
        Ok(Config { core, failure })
    }

    fn keys(&self) -> Vec<String> {
        self.core.keys().to_vec()
    }

    fn has(&self, key: &str) -> bool {
        self.core.has(key)
    }

    fn is_section(&self, name: &str) -> bool {
        self.core.is_section(name)
    }

    fn r#type(&self, py: Python<'_>, key: &str) -> PyResult<&'static str> {
        done(py, &self.failure, self.core.type_of(key)).map(layeredcfg::Type::name)
    }

    fn default<'py>(&self, py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
        value_to_python(py, done(py, &self.failure, self.core.default_value(key))?)
    }

    fn variable(&self, key: &str) -> String {
        self.core.variable(key)
    }

    fn get<'py>(&self, py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
        value_to_python(py, &done(py, &self.failure, self.core.get(key))?)
    }

    fn source(&self, py: Python<'_>, key: &str) -> PyResult<&'static str> {
        done(py, &self.failure, self.core.source(key)).map(layeredcfg::Source::name)
    }

    fn references(&self, py: Python<'_>, key: &str) -> PyResult<Vec<String>> {
        done(py, &self.failure, self.core.references(key))
    }

    fn shown<'py>(&self, py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
        value_to_python(py, &done(py, &self.failure, self.core.shown(key))?)
    }

    fn path<'py>(&self, py: Python<'py>, key: &str) -> PyResult<Bound<'py, PyAny>> {
        path_to_python(py, &done(py, &self.failure, self.core.path(key))?)
    }

    fn cast<'py>(&self, py: Python<'py>, key: &str, raw: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let raw = raw_from_python(raw)?;
        value_to_python(py, &done(py, &self.failure, self.core.cast(key, raw))?)
    }

    /// (key, source, variable, file or None, text, expected, kind, failure, entry, reason; the last three or None).
    fn problems<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let problems = done(py, &self.failure, Ok(self.core.problems()))?;
        let out = PyList::empty(py);
        for problem in problems {
            let file = match &problem.file {
                Some(file) => path_to_python(py, file)?,
                None => py.None().into_bound(py),
            };
            out.append((
                problem.key,
                problem.source.name(),
                problem.variable,
                file,
                to_python(py, problem.text.as_bytes())?,
                problem.expected.name(),
                problem.kind.name(),
                problem.failure.map(layeredcfg::PassFailure::name),
                problem.entry,
                problem.reason,
            ))?;
        }
        Ok(out)
    }

    fn set(&mut self, py: Python<'_>, key: &str, raw: &Bound<'_, PyAny>) -> PyResult<()> {
        let raw = raw_from_python(raw)?;
        done(py, &self.failure, self.core.set(key, raw))
    }

    fn unset(&mut self, py: Python<'_>, key: &str) -> PyResult<()> {
        done(py, &self.failure, self.core.unset(key))
    }

    fn clear_overrides(&mut self) {
        self.core.clear_overrides();
    }

    fn override_values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for (key, raw) in self.core.override_values() {
            out.append((key, raw_to_python(py, raw)?))?;
        }
        Ok(out)
    }

    fn overrides<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for (key, text) in self.core.overrides() {
            out.append((key, to_python(py, text.as_bytes())?))?;
        }
        Ok(out)
    }

    fn user_values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (key, value) in self.core.user_values() {
            out.set_item(key, value_to_python(py, &value)?)?;
        }
        Ok(out)
    }

    fn file_values<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let out = PyDict::new(py);
        for (name, text) in self.core.file_values() {
            out.set_item(to_python(py, name.as_bytes())?, to_python(py, text.as_bytes())?)?;
        }
        Ok(out)
    }

    #[pyo3(signature = (values, file = None))]
    fn set_file_values(&mut self, values: &Bound<'_, PyDict>, file: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let mut read = BTreeMap::new();
        for (name, text) in values.iter() {
            read.insert(from_python(&name)?, from_python(&text)?);
        }
        let file = file.map(path_from_python).transpose()?.flatten();
        self.core.set_file_values(read, file.as_deref());
        Ok(())
    }

    fn reload_files(&mut self, py: Python<'_>) -> PyResult<()> {
        done(py, &self.failure, self.core.reload_files())
    }

    fn state(&self) -> State {
        State(self.core.state())
    }

    fn restore(&mut self, state: &State) {
        self.core.restore(&state.0);
    }

    #[pyo3(signature = (key, raw, file = None))]
    fn persist<'py>(
        &mut self,
        py: Python<'py>,
        key: &str,
        raw: &Bound<'py, PyAny>,
        file: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let raw = raw_from_python(raw)?;
        let file = file.map(path_from_python).transpose()?.flatten();
        let value = done(py, &self.failure, self.core.persist(key, raw, file.as_deref()))?;
        value_to_python(py, &value)
    }
}

/// A value as text, as the core writes it.
#[pyfunction]
fn to_text<'py>(py: Python<'py>, value: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    match raw_from_python(value)? {
        Raw::Text(text) => to_python(py, text.as_bytes()),
        Raw::Bool(b) => Value::Bool(b).to_string().into_bound_py_any(py),
        Raw::Int(i) => Value::Int(i).to_string().into_bound_py_any(py),
        Raw::Float(d) => Value::Float(d).to_string().into_bound_py_any(py),
        Raw::List(items) => Value::List(items).to_string().into_bound_py_any(py),
    }
}

/// The first file `name` in `start` or a directory above it.
#[pyfunction]
fn find_upward<'py>(
    py: Python<'py>,
    name: &Bound<'py, PyAny>,
    start: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let found = layeredcfg::find_upward(from_python(name)?, from_python(start)?);
    found.map(|path| path_to_python(py, &path)).transpose()
}

/// What a character beyond ASCII is to the running Python: whitespace as `str.isspace()` takes it, a decimal digit as
/// `unicodedata.decimal()` gives it. The core asks for each such character it reads, so that numbers and text read as
/// this Python reads them, with its Unicode version and not that of the Python the module was built with (one wheel
/// serves every Python from 3.10).
fn python_kind(c: char) -> CharKind {
    static DECIMAL: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
    Python::attach(|py| {
        let text = PyString::new(py, c.encode_utf8(&mut [0; 4]));
        if text.call_method0("isspace").and_then(|space| space.extract::<bool>()).unwrap_or(false) {
            return CharKind::Space;
        }
        let decimal = DECIMAL.get_or_try_init(py, || py.import("unicodedata")?.getattr("decimal").map(Bound::unbind));
        // decimal(c, None) is the value of a decimal digit, None for another character.
        match decimal.and_then(|decimal| decimal.bind(py).call1((text, py.None()))?.extract::<Option<u8>>()) {
            Ok(Some(digit)) => CharKind::Digit(digit),
            _ => CharKind::Other,
        }
    })
}

/// The Rust core of layeredcfg.
#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    layeredcfg::text::set_beyond_ascii(python_kind);
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("Error", m.py().get_type::<Error>())?;
    m.add_class::<Config>()?;
    m.add_class::<State>()?;
    m.add_function(wrap_pyfunction!(to_text, m)?)?;
    m.add_function(wrap_pyfunction!(find_upward, m)?)?;
    Ok(())
}
