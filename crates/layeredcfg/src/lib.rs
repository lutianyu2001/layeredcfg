//! layeredcfg: layered configuration.
//!
//! A TOML file of defaults says which settings there are and the type of each: that of its default. A setting's value
//! is taken from the highest layer that has one:
//!
//! ```text
//! defaults (the TOML file) < the user's TOML files < env-style files < the environment < overrides (the command line)
//! ```
//!
//! and converted to its default's type; a value that does not convert is an error, not a guess. The user's TOML files
//! have the keys of the defaults. A setting's name in the environment and in the env-style files is the prefix and its
//! key upper-cased, dots made underscores: `server.port` is `APP_SERVER_PORT` with the prefix `APP_`. Any layer but
//! the defaults and the overrides can be turned off ([`Options::disabled`]).
//!
//! Text from the environment and the files is bytes ([`OsString`]), which need not be UTF-8: a value that is not is an
//! invalid value when it is converted. POSIX only.
//!
//! A text setting's value may refer to entries of pass, the standard Unix password manager, in every layer but the
//! defaults: the whole value `ref+pass://<entry>`, or `{ref+pass://<entry>}` anywhere in it
//! (`postgres://app:{ref+pass://db/app}@db.local/app`), which `{{ref+pass://` writes as text. A reference gives the
//! first line `pass show <entry>` writes, or with `#<n>` its line `n` and with `#<field>` the value of its line
//! `<field>: <value>` (`ref+pass://db/app#username`). An entry is read when a value that refers to it is first asked
//! for ([`Config::get`], [`Config::path`]) and kept for the configuration's life (until [`Config::reload_files`]);
//! [`Config::shown`] gives a value that refers to pass as `***` without running pass, and no error's message has it.
//!
//! The only `unsafe` code is the lookup of a home directory in the password database (the C library's `getpwuid_r`
//! and `getpwnam_r`), in its own module, which alone may have it.
#![deny(unsafe_code)]

mod config;
mod files;
mod pass;
mod passwd;

// Not part of the API: public for the fuzz targets.
#[doc(hidden)]
pub mod envfile;
#[doc(hidden)]
pub mod reference;
#[doc(hidden)]
pub mod text;

#[cfg(kani)]
mod proofs;

// The Rust examples of the READMEs, compiled as doctests (`cargo test`), so that they stay right. The READMEs are
// links in the crate's directory, so that the package has them.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
#[cfg(doctest)]
#[doc = include_str!("../README_CN.md")]
pub struct ReadmeCnDoctests;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub use config::Config;
pub use files::find_upward;

/// The types a setting can have, those a TOML default can have that the other layers can write as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Bool,
    Int,
    Float,
    String,
    List,
}

impl Type {
    /// "bool", "int", "float", "string", "list".
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Type::Bool => "bool",
            Type::Int => "int",
            Type::Float => "float",
            Type::String => "string",
            Type::List => "list",
        }
    }
}

/// A setting's value, of its type.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<String>),
}

impl Value {
    #[must_use]
    pub fn type_of(&self) -> Type {
        match self {
            Value::Bool(_) => Type::Bool,
            Value::Int(_) => Type::Int,
            Value::Float(_) => Type::Float,
            Value::Str(_) => Type::String,
            Value::List(_) => Type::List,
        }
    }
}

/// The value as text: true and false as True and False, floats as their shortest round-tripping form with a ".0" when
/// that has no point or exponent (as Python writes them), lists comma-separated.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => f.write_str(if *b { "True" } else { "False" }),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(d) => f.write_str(&text::format_float(*d)),
            Value::Str(s) => f.write_str(s),
            Value::List(items) => f.write_str(&items.join(",")),
        }
    }
}

/// A value as a caller gives it: text to convert, or a value converted from its type.
#[derive(Clone, Debug, PartialEq)]
pub enum Raw {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(OsString),
    List(Vec<String>),
}

impl From<Value> for Raw {
    fn from(value: Value) -> Self {
        match value {
            Value::Bool(b) => Raw::Bool(b),
            Value::Int(i) => Raw::Int(i),
            Value::Float(d) => Raw::Float(d),
            Value::Str(s) => Raw::Text(s.into()),
            Value::List(items) => Raw::List(items),
        }
    }
}

impl From<bool> for Raw {
    fn from(value: bool) -> Self {
        Raw::Bool(value)
    }
}

impl From<i64> for Raw {
    fn from(value: i64) -> Self {
        Raw::Int(value)
    }
}

impl From<f64> for Raw {
    fn from(value: f64) -> Self {
        Raw::Float(value)
    }
}

impl From<&str> for Raw {
    fn from(value: &str) -> Self {
        Raw::Text(value.into())
    }
}

impl From<String> for Raw {
    fn from(value: String) -> Self {
        Raw::Text(value.into())
    }
}

impl From<OsString> for Raw {
    fn from(value: OsString) -> Self {
        Raw::Text(value)
    }
}

impl From<Vec<String>> for Raw {
    fn from(value: Vec<String>) -> Self {
        Raw::List(value)
    }
}

/// Where a setting's value comes from: the layers, from the lowest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Default,
    /// The user's TOML files.
    User,
    /// The env-style files.
    File,
    Env,
    Override,
}

impl Source {
    /// "default", "user", "file", "env", "override".
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Source::Default => "default",
            Source::User => "user",
            Source::File => "file",
            Source::Env => "env",
            Source::Override => "override",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// No such setting.
    UnknownKey,
    /// A value that does not convert to the setting's type.
    InvalidValue,
    /// An override of a setting that only the files and the environment may change.
    FileOnly,
    /// persist for a setting that is not to be written.
    NotPersisted,
    /// The TOML file cannot be read, or holds what is no setting; or the options name a setting or a layer wrongly.
    BadDefaults,
    /// One of the user's TOML files is no TOML, or holds what is no setting or a value that does not convert.
    BadUserFile,
    /// A file that cannot be read or written.
    Io,
    /// A value that refers to pass and cannot be read from it: [`Error::pass_failure`] says why.
    Pass,
}

/// Why a value could not be read from pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PassFailure {
    /// `{ref+pass://` without the `}` that closes it.
    Unclosed,
    /// The entry's name is none pass is given: empty, beginning with `-`, or with a NUL or a line break.
    BadEntry,
    /// What follows the last `#` is no line number or field: empty, `0`, a number beginning with `0`, or one too large.
    BadFragment,
    /// The program could not be started (not found on `PATH`, not executable).
    NotStarted,
    /// It exited with a status other than 0, or was stopped by a signal; the reason has what it wrote to its standard
    /// error.
    Failed,
    /// It did not end within [`Options::pass_timeout`], and was killed.
    TimedOut,
    /// What it wrote is not UTF-8.
    NotUtf8,
    /// The entry has no line of the number `#<n>` asks for.
    NoLine,
    /// The entry has no line `<field>: <value>` for the field `#<field>` asks for.
    NoField,
}

impl PassFailure {
    /// `unclosed`, `bad_entry`, `bad_fragment`, `not_started`, `failed`, `timed_out`, `not_utf8`, `no_line`,
    /// `no_field`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            PassFailure::Unclosed => "unclosed",
            PassFailure::BadEntry => "bad_entry",
            PassFailure::BadFragment => "bad_fragment",
            PassFailure::NotStarted => "not_started",
            PassFailure::Failed => "failed",
            PassFailure::TimedOut => "timed_out",
            PassFailure::NotUtf8 => "not_utf8",
            PassFailure::NoLine => "no_line",
            PassFailure::NoField => "no_field",
        }
    }
}

#[derive(Clone)]
pub struct Error {
    kind: ErrorKind,
    key: String,
    message: String,
    raw: Option<Raw>,
    expected: Option<Type>,
    /// `Pass`: boxed, so that an `Error` stays small to return.
    detail: Option<Box<Detail>>,
}

/// What an error about pass says besides its message.
#[derive(Clone, Default)]
pub(crate) struct Detail {
    pub(crate) entry: Option<OsString>,
    pub(crate) fragment: Option<String>,
    pub(crate) failure: Option<PassFailure>,
    pub(crate) reason: Option<String>,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, key: impl Into<String>, message: impl Into<String>) -> Self {
        Error { kind, key: key.into(), message: message.into(), raw: None, expected: None, detail: None }
    }

    pub(crate) fn with_detail(self, detail: Detail) -> Self {
        Error { detail: Some(Box::new(detail)), ..self }
    }

    fn detail(&self) -> Option<&Detail> {
        self.detail.as_deref()
    }

    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The setting, empty when the error is no setting's.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// `InvalidValue`: the value that did not convert, also a secret setting's (whose message has *** in its place).
    #[must_use]
    pub fn raw(&self) -> Option<&Raw> {
        self.raw.as_ref()
    }

    /// `InvalidValue`: the type it should have converted to.
    #[must_use]
    pub fn expected(&self) -> Option<Type> {
        self.expected
    }

    /// `Pass`: the entry of pass the value was to be read from; nothing for [`PassFailure::Unclosed`].
    #[must_use]
    pub fn entry(&self) -> Option<&OsStr> {
        self.detail()?.entry.as_deref()
    }

    /// `Pass`: what follows the last `#` of the reference, when there is a `#`.
    #[must_use]
    pub fn fragment(&self) -> Option<&str> {
        self.detail()?.fragment.as_deref()
    }

    /// `Pass`: why the value could not be read.
    #[must_use]
    pub fn pass_failure(&self) -> Option<PassFailure> {
        self.detail()?.failure
    }

    /// `Pass`: what went wrong, as the message says it after the entry (with what pass wrote to its standard error,
    /// trimmed and its control characters made spaces, when it failed).
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.detail()?.reason.as_deref()
    }
}

/// Without the value, which may be a secret's: the message has it otherwise.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Error")
            .field("kind", &self.kind)
            .field("key", &self.key)
            .field("message", &self.message)
            .field("expected", &self.expected)
            .field("entry", &self.entry())
            .field("fragment", &self.fragment())
            .field("pass_failure", &self.pass_failure())
            .finish_non_exhaustive()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// How the environment is read: the process's own unless a binding gives its language's, so that the two always agree
/// (Python's os.environ is a copy that the C library's environment does not follow). It is only ever read: persist
/// keeps what it writes in the configuration, and the process's environment stays as it is.
#[derive(Clone)]
pub struct Environment {
    get: Arc<Lookup>,
}

type Lookup = dyn Fn(&OsStr) -> Option<OsString> + Send + Sync;

impl Environment {
    /// The process's environment.
    #[must_use]
    pub fn process() -> Self {
        Environment::new(|name| {
            // A name std::env would refuse is no variable.
            let bytes = std::os::unix::ffi::OsStrExt::as_bytes(name);
            if bytes.is_empty() || bytes.contains(&b'=') || bytes.contains(&0) {
                return None;
            }
            std::env::var_os(name)
        })
    }

    pub fn new(get: impl Fn(&OsStr) -> Option<OsString> + Send + Sync + 'static) -> Self {
        Environment { get: Arc::new(get) }
    }

    #[must_use]
    pub fn get(&self, name: &OsStr) -> Option<OsString> {
        (self.get)(name)
    }
}

impl Default for Environment {
    fn default() -> Self {
        Environment::process()
    }
}

impl fmt::Debug for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Environment")
    }
}

/// What is wrong with a value of the environment or of the env-style files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProblemKind {
    /// It does not convert to its setting's type.
    InvalidValue,
    /// It refers to pass wrongly: `{ref+pass://` never closed, an entry pass is not given, or a fragment that is no line
    /// number or field ([`PassFailure::Unclosed`], [`PassFailure::BadEntry`], [`PassFailure::BadFragment`]).
    BadReference,
}

impl ProblemKind {
    /// `invalid_value`, `bad_reference`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ProblemKind::InvalidValue => "invalid_value",
            ProblemKind::BadReference => "bad_reference",
        }
    }
}

/// A value of the environment or of a file that is wrong: one that does not convert to its setting's type, or that
/// refers to pass wrongly.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub kind: ProblemKind,
    pub key: String,
    /// `Source::Env` or `Source::File`.
    pub source: Source,
    /// Its name there.
    pub variable: String,
    /// The file it is written in; nothing for the environment.
    pub file: Option<PathBuf>,
    /// What is written.
    pub text: OsString,
    pub expected: Type,
    /// `BadReference`: what is wrong, as [`Error::pass_failure`] gives it.
    pub failure: Option<PassFailure>,
    /// `BadReference`: the entry, as [`Error::entry`] gives it.
    pub entry: Option<String>,
    /// `BadReference`: what is wrong in words, as [`Error::reason`] gives it.
    pub reason: Option<String>,
}

/// A value read from a file, and the file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileValue {
    pub(crate) text: OsString,
    pub(crate) file: Option<PathBuf>,
}

/// A value read from one of the user's TOML files, and the file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UserValue {
    pub(crate) value: Value,
    pub(crate) file: PathBuf,
}

/// A variable persist wrote while the environment had it: its value then, and what was written. It is the variable's
/// value for as long as the environment still has that value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Written {
    pub(crate) seen: OsString,
    pub(crate) text: OsString,
}

/// The overrides, what was read from the files and what persist wrote, to be put back with [`Config::restore`]
/// (tests).
#[derive(Clone, Debug, Default)]
pub struct State {
    overrides: Vec<(String, Raw)>,
    user: BTreeMap<String, UserValue>,
    files: BTreeMap<OsString, FileValue>,
    written: BTreeMap<OsString, Written>,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// What the names of the environment and the env-style files begin with.
    pub prefix: String,
    /// The user's TOML files, with the keys of the defaults, read in this order: a later file wins over an earlier
    /// one. A file that is not there is passed over.
    pub user_files: Vec<PathBuf>,
    /// Env-style files (KEY=value lines), read in this order: a later file wins over an earlier one.
    pub files: Vec<PathBuf>,
    /// Where persist writes when it is given no file: this one, or else the last of `files`.
    pub write_file: Option<PathBuf>,
    /// What a relative path ([`Config::path`]) is relative to; nothing leaves it relative.
    pub root: Option<PathBuf>,
    /// Settings that only the files and the environment may change: an override of one is refused.
    pub file_only: BTreeSet<String>,
    /// The layers turned off: [`Source::User`], [`Source::File`], [`Source::Env`]. None of their values is read; the
    /// environment is still read for `~` in a path and for `${NAME}` in an env-style file.
    pub disabled: BTreeSet<Source>,
    /// Settings persist may write into a file.
    pub persisted: BTreeSet<String>,
    /// Settings [`Config::shown`] masks, and whose value an error's message has as `***`. A value that refers to pass
    /// is masked whether its setting is here or not.
    pub secret: BTreeSet<String>,
    pub environment: Environment,
    /// The program that reads an entry of pass (`<program> show <entry>`): `pass` by default, looked up on the
    /// process's `PATH`; another store with the same command line (`gopass`) or a path to a program.
    pub pass_program: OsString,
    /// How long the program may take before it is killed and the value is an error: 30 seconds by default.
    pub pass_timeout: Duration,
    /// Whether a text setting's value may refer to pass (`true` by default). With references on, whoever can give a text
    /// setting a value (the environment, the files, what the program passes to [`Config::set`] and
    /// [`Config::persist`]) can read any entry of the store the process can read; a program that takes values from a
    /// party it trusts less than its user turns them off. Off, `ref+pass://` and `{ref+pass://` are text like any
    /// other: nothing is read, checked, masked or refused for them, and pass never runs.
    pub pass_references: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            prefix: String::new(),
            user_files: Vec::new(),
            files: Vec::new(),
            write_file: None,
            root: None,
            file_only: BTreeSet::new(),
            disabled: BTreeSet::new(),
            persisted: BTreeSet::new(),
            secret: BTreeSet::new(),
            environment: Environment::default(),
            pass_program: OsString::from("pass"),
            pass_timeout: Duration::from_secs(30),
            pass_references: true,
        }
    }
}
