//! What the tests share: the defaults, a directory of the test's own and an environment the test sets as it likes.
#![allow(dead_code)] // each test crate uses some

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use layeredcfg::{Config, Environment, Options, Value};

pub const DEFAULTS: &str = r#"# The test's defaults.
[server]
port = 8420
host = "0.0.0.0"

[notify]
enabled = true
topic = ""
token = ""

[quota]
ratio = 1.0
hosts = []

[log]
max_mib = 10.0
dir = "data/logs"
"#;

/// A directory of the test's own, removed when it is dropped.
pub struct Scratch {
    pub dir: PathBuf,
}

impl Scratch {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let name = format!("layeredcfg-test-{}-{}-{nanos}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }

    pub fn write(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    pub fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// An environment the test sets as it likes.
#[derive(Clone, Default)]
pub struct FakeEnvironment {
    values: Arc<Mutex<BTreeMap<OsString, OsString>>>,
}

impl FakeEnvironment {
    pub fn set(&self, name: &str, value: &str) {
        self.values.lock().unwrap().insert(name.into(), value.into());
    }

    pub fn value(&self, name: &str) -> Option<OsString> {
        self.values.lock().unwrap().get(OsStr::new(name)).cloned()
    }

    pub fn get(&self) -> Environment {
        let values = Arc::clone(&self.values);
        Environment::new(move |name: &OsStr| values.lock().unwrap().get(name).cloned())
    }
}

pub fn options(environment: &FakeEnvironment, files: &[&Path]) -> Options {
    Options {
        prefix: "APP_".to_owned(),
        files: files.iter().map(|file| file.to_path_buf()).collect(),
        root: Some("/srv/app".into()),
        file_only: ["log.max_mib".to_owned()].into(),
        persisted: ["quota.ratio".to_owned()].into(),
        secret: ["notify.topic".to_owned(), "notify.token".to_owned()].into(),
        environment: environment.get(),
        ..Options::default()
    }
}

pub fn plain(environment: &FakeEnvironment) -> Options {
    Options { environment: environment.get(), ..Options::default() }
}

pub fn parse(toml: &str, options: Options) -> Config {
    Config::parse(toml, options, "defaults").unwrap()
}

pub fn get(config: &Config, key: &str) -> Value {
    config.get(key).unwrap()
}

pub fn with_user_files(environment: &FakeEnvironment, user_files: &[&Path], files: &[&Path]) -> Options {
    Options { user_files: user_files.iter().map(|file| file.to_path_buf()).collect(), ..options(environment, files) }
}
