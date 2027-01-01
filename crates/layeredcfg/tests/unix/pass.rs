//! Text values that refer to entries of pass, `ref+pass://<entry>` and `{ref+pass://<entry>}`, read with a program of
//! the test's own in the place of pass.

// The helpers of the tests fail the test they are called from by panicking, as the tests do.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use layeredcfg::{Config, Environment, ErrorKind, Options, PassFailure, ProblemKind, Source, Value};

const DEFAULTS: &str = r#"[server]
port = 8420
host = "0.0.0.0"
hosts = []

[notify]
token = ""
"#;

/// What the fake pass does, by the entry it is given (`<program> show <entry>`).
const FAKE_PASS: &str = r#"#!/bin/sh
[ "$1" = show ] && [ "$#" = 2 ] || { echo "usage: $0 show <entry>" >&2; exit 2; }
case "$2" in
  app/token) printf 'secret-token\nsecond line\n' ;;
  app/crlf) printf 'crlf-value\r\nsecond line\r\n' ;;
  app/fields) printf 'pw\nusername: sky\nurl:\thttps://x:1\nempty:\n\nuser name: spaced\nusername: second\n' ;;
  app/first-is-field) printf 'username: first\nother: 1\n' ;;
  app/no-newline) printf 'last' ;;
  app/empty) ;;
  app/latin1) printf 'caf\351\n' ;;
  app/slow) sleep 5 ;;
  app/closes) exec >&- 2>&-; sleep 5 ;;
  app/lingers) printf 'late\n'; exec >&- 2>&-; sleep 0.2 ;;
  app/killed) kill -9 $$ ;;
  count/*) echo called >> "${2#count}"; echo counted ;;
  missing/*) echo "Error: $2 is not in the password store." >&2; exit 1 ;;
  *) printf '%s|%s\n' "$#" "$2" ;;
esac
"#;

/// The fake pass, written once before any test runs it: a program being written cannot be run (ETXTBSY), and another
/// test's process started meanwhile would keep it open for writing.
fn fake_pass() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("layeredcfg-pass-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("pass");
        fs::write(&program, FAKE_PASS).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    })
}

/// A directory of the test's own, removed when it is dropped.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let name = format!("layeredcfg-pass-{}-{}-{nanos}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.dir.join(name);
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// An environment the test sets as it likes.
#[derive(Clone, Default)]
struct FakeEnvironment {
    values: Arc<Mutex<BTreeMap<OsString, OsString>>>,
}

impl FakeEnvironment {
    fn set(&self, name: &str, value: impl Into<OsString>) {
        self.values.lock().unwrap().insert(name.into(), value.into());
    }

    fn remove(&self, name: &str) {
        self.values.lock().unwrap().remove(OsStr::new(name));
    }

    fn get(&self) -> Environment {
        let values = Arc::clone(&self.values);
        Environment::new(move |name: &OsStr| values.lock().unwrap().get(name).cloned())
    }
}

fn options(environment: &FakeEnvironment) -> Options {
    Options {
        prefix: "APP_".to_owned(),
        environment: environment.get(),
        pass_program: fake_pass().into(),
        ..Options::default()
    }
}

fn with_files(environment: &FakeEnvironment, files: &[&Path]) -> Options {
    Options { files: files.iter().map(|file| file.to_path_buf()).collect(), ..options(environment) }
}

fn parse(options: Options) -> Config {
    Config::parse(DEFAULTS, options, "defaults").unwrap()
}

fn text(value: &str) -> Value {
    Value::Str(value.to_owned())
}

#[test]
fn pass_is_run_as_pass_from_path_and_given_30_seconds_unless_the_options_say_otherwise() {
    let options = Options::default();
    assert_eq!(options.pass_program, "pass");
    assert_eq!(options.pass_timeout, Duration::from_secs(30));
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn a_whole_value_reference_is_the_first_line_of_its_entry() {
    let environment = FakeEnvironment::default();
    let config = parse(options(&environment));
    environment.set("APP_SERVER_HOST", "ref+pass://app/token");
    assert_eq!(config.get("server.host").unwrap(), text("secret-token"));
    assert_eq!(config.source("server.host").unwrap(), Source::Env);
    assert_eq!(config.references("server.host").unwrap(), ["app/token"]);
    assert_eq!(config.path("server.host").unwrap(), PathBuf::from("secret-token"));
    // The line ending, \r\n too, is not part of the value; a last line without one, or no line at all, is read.
    for (entry, value) in [("app/crlf", "crlf-value"), ("app/no-newline", "last"), ("app/empty", "")] {
        environment.set("APP_SERVER_HOST", format!("ref+pass://{entry}"));
        assert_eq!(config.get("server.host").unwrap(), text(value), "{entry}");
    }
    // The entry is the rest of the value, braces and all, given as one argument and never read by a shell.
    let entry = "a b;$(touch x)'\"*{}";
    environment.set("APP_SERVER_HOST", format!("ref+pass://{entry}"));
    assert_eq!(config.get("server.host").unwrap(), text(&format!("2|{entry}")));
    assert!(config.references("server.port").unwrap().is_empty());
    // Only the whole value: the prefix later in it is text.
    environment.set("APP_SERVER_HOST", " ref+pass://app/token");
    assert_eq!(config.get("server.host").unwrap(), text(" ref+pass://app/token"));
    assert!(config.references("server.host").unwrap().is_empty());
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn references_inside_a_value_are_replaced_and_what_pass_gives_is_not_read_again() {
    let environment = FakeEnvironment::default();
    let config = parse(options(&environment));
    environment.set("APP_SERVER_HOST", "postgres://app:{ref+pass://app/token}@db.local/{ref+pass://app/crlf}");
    assert_eq!(config.get("server.host").unwrap(), text("postgres://app:secret-token@db.local/crlf-value"));
    assert_eq!(config.references("server.host").unwrap(), ["app/token", "app/crlf"]);
    // Side by side, and the same entry twice.
    environment.set("APP_SERVER_HOST", "{ref+pass://app/no-newline}{ref+pass://app/no-newline}");
    assert_eq!(config.get("server.host").unwrap(), text("lastlast"));
    // An entry runs to the first `}`.
    environment.set("APP_SERVER_HOST", "<{ref+pass://x{y}z}>");
    assert_eq!(config.get("server.host").unwrap(), text("<2|x{yz}>"));
    // `{{ref+pass://` is the text `{ref+pass://`, also in a value that has references, and only that opening is
    // escaped.
    environment.set("APP_SERVER_HOST", "{{ref+pass://app/token} {ref+pass://app/no-newline} {{x} {{{ref+pass://y}");
    assert_eq!(config.get("server.host").unwrap(), text("{ref+pass://app/token} last {{x} {{ref+pass://y}"));
    assert_eq!(config.references("server.host").unwrap(), ["app/no-newline"]);
    // What pass gives is the value, a reference in it included.
    environment.set("APP_SERVER_HOST", "[{ref+pass://{ref+pass://app/token}]");
    assert_eq!(config.get("server.host").unwrap(), text("[2|{ref+pass://app/token]"));
    environment.set("APP_SERVER_HOST", "ref+pass://ref+pass://app/token");
    assert_eq!(config.get("server.host").unwrap(), text("2|ref+pass://app/token"));
}

#[test]
fn a_value_that_refers_to_pass_is_shown_masked_without_pass_being_run() {
    let environment = FakeEnvironment::default();
    // A program that is not there: `shown` and `references` do not run it.
    let config = parse(Options { pass_program: "/nonexistent/pass".into(), ..options(&environment) });
    for value in ["ref+pass://app/token", "public part {ref+pass://app/token}"] {
        environment.set("APP_SERVER_HOST", value);
        assert_eq!(config.shown("server.host").unwrap(), text("***"), "{value}");
    }
    assert_eq!(config.references("server.host").unwrap(), ["app/token"]);
    // A value without references is shown as it is, the escape undone.
    environment.set("APP_SERVER_HOST", "{{ref+pass://x}");
    assert_eq!(config.shown("server.host").unwrap(), text("{ref+pass://x}"));
    environment.remove("APP_SERVER_HOST");
    assert_eq!(config.shown("server.host").unwrap(), text("0.0.0.0"));
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn every_layer_above_the_defaults_takes_references_on_its_final_text() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    environment.set("ENTRY", "app/token");
    // In an env-style file the reference is read after its quotes and its `${NAME}`.
    let file =
        scratch.write(".env", "APP_SERVER_HOST=\"ref+pass://${ENTRY}\"\nAPP_NOTIFY_TOKEN='{ref+pass://app/crlf}'\n");
    let user = scratch.write("user.toml", "[server]\nhost = \"ref+pass://app/no-newline\"\n");
    let mut config = parse(Options { user_files: vec![user.clone()], ..with_files(&environment, &[&file]) });
    assert_eq!(config.get("server.host").unwrap(), text("secret-token"));
    assert_eq!(config.source("server.host").unwrap(), Source::File);
    assert_eq!(config.get("notify.token").unwrap(), text("crlf-value"));
    // The user's TOML file.
    let user_only = parse(Options { user_files: vec![user], ..options(&environment) });
    assert_eq!(user_only.get("server.host").unwrap(), text("last"));
    assert_eq!(user_only.source("server.host").unwrap(), Source::User);
    // An override.
    config.set("server.host", "{ref+pass://app/crlf}!").unwrap();
    assert_eq!(config.get("server.host").unwrap(), text("crlf-value!"));
    assert_eq!(config.source("server.host").unwrap(), Source::Override);
    config.unset("server.host").unwrap();
    // The environment, over the files.
    environment.set("APP_SERVER_HOST", "ref+pass://app/crlf");
    assert_eq!(config.get("server.host").unwrap(), text("crlf-value"));
    assert_eq!(config.source("server.host").unwrap(), Source::Env);
}

#[test]
fn a_default_that_refers_to_pass_is_refused_and_one_that_escapes_is_text() {
    let environment = FakeEnvironment::default();
    for toml in
        ["token = \"ref+pass://app/token\"\n", "token = \"a{ref+pass://app/token}\"\n", "token = \"{ref+pass://\"\n"]
    {
        let error = Config::parse(toml, options(&environment), "defaults").expect_err(toml);
        assert_eq!(error.kind(), ErrorKind::BadDefaults, "{toml}");
        assert!(error.message().contains("refers to pass"), "{}", error.message());
    }
    let error = Config::parse("[a]\nb = \"ref+pass://x\"\n", options(&environment), "defaults").unwrap_err();
    assert_eq!(
        error.message(),
        "defaults:2:5: `a.b` refers to pass (`ref+pass://` or `{ref+pass://`), which only the layers above the defaults may"
    );
    let config = Config::parse("token = \"{{ref+pass://x}\"\n", options(&environment), "defaults").unwrap();
    assert_eq!(config.get("token").unwrap(), text("{ref+pass://x}"));
    assert!(config.references("token").unwrap().is_empty());
}

#[test]
fn a_reference_for_a_setting_that_is_not_text_is_a_value_that_does_not_convert() {
    let environment = FakeEnvironment::default();
    let config = parse(Options { pass_program: "/nonexistent/pass".into(), ..options(&environment) });
    environment.set("APP_SERVER_PORT", "ref+pass://app/port");
    let error = config.get("server.port").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidValue);
    assert_eq!(error.message(), "invalid value for `server.port`: \"ref+pass://app/port\" (expected int)");
    assert_eq!(config.problems()[0].kind, ProblemKind::InvalidValue);
    // A list's items are text, but not a text setting's: no reference is followed in them.
    environment.set("APP_SERVER_HOSTS", "ref+pass://a,{ref+pass://b}");
    assert_eq!(
        config.get("server.hosts").unwrap(),
        Value::List(vec!["ref+pass://a".to_owned(), "{ref+pass://b}".to_owned()])
    );
    assert!(config.references("server.hosts").unwrap().is_empty());
}

#[test]
fn a_reference_written_wrongly_is_an_error_and_a_problem_found_without_running_pass() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let mut config = parse(Options { pass_program: "/nonexistent/pass".into(), ..options(&environment) });
    for (value, failure, entry) in [
        ("x{ref+pass://app/token", PassFailure::Unclosed, None),
        ("{ref+pass://a}{ref+pass://", PassFailure::Unclosed, None),
        ("ref+pass://", PassFailure::BadEntry, Some("")),
        ("ref+pass://-x", PassFailure::BadEntry, Some("-x")),
        ("ref+pass://a\nb", PassFailure::BadEntry, Some("a\nb")),
        ("{ref+pass://ok}{ref+pass://}", PassFailure::BadEntry, Some("")),
    ] {
        environment.set("APP_NOTIFY_TOKEN", value);
        for error in [
            config.get("notify.token").unwrap_err(),
            config.shown("notify.token").unwrap_err(),
            config.references("notify.token").unwrap_err(),
        ] {
            assert_eq!(error.kind(), ErrorKind::Pass, "{value:?}");
            assert_eq!(error.pass_failure(), Some(failure), "{value:?}");
            assert_eq!(error.entry(), entry.map(OsStr::new), "{value:?}");
        }
        let problems = config.problems();
        assert_eq!(problems.len(), 1, "{value:?}");
        assert_eq!(problems[0].kind, ProblemKind::BadReference);
        assert_eq!(problems[0].failure, Some(failure));
        assert_eq!(problems[0].entry.as_deref(), entry);
        assert_eq!(problems[0].variable, "APP_NOTIFY_TOKEN");
    }
    environment.set("APP_NOTIFY_TOKEN", "x{ref+pass://app/token");
    let error = config.get("notify.token").unwrap_err();
    assert_eq!(error.message(), "cannot read `notify.token` from pass: a `{ref+pass://` in it is never closed by `}`");
    environment.set("APP_NOTIFY_TOKEN", "ref+pass://-x");
    assert_eq!(
        config.get("notify.token").unwrap_err().message(),
        "cannot read `notify.token` from the pass entry \"-x\": no entry has such a name (empty, beginning with '-', \
         or with a NUL or a line break)"
    );
    environment.remove("APP_NOTIFY_TOKEN");
    // An override is checked as it is set, and a user's file as it is read.
    let error = config.set("notify.token", "{ref+pass://x").unwrap_err();
    assert_eq!((error.kind(), error.pass_failure()), (ErrorKind::Pass, Some(PassFailure::Unclosed)));
    assert_eq!(config.source("notify.token").unwrap(), Source::Default);
    let user = scratch.write("user.toml", "[notify]\ntoken = \"ref+pass://-x\"\n");
    let error = Config::parse(DEFAULTS, Options { user_files: vec![user], ..options(&environment) }, "d").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::BadUserFile);
    assert!(error.message().contains(":2:") && error.message().contains("\"-x\""), "{}", error.message());
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn each_way_pass_can_fail_is_its_own_error_with_the_setting_the_entry_and_what_pass_said() {
    let environment = FakeEnvironment::default();
    let config = parse(options(&environment));
    let impatient = parse(Options { pass_timeout: Duration::from_millis(300), ..options(&environment) });
    let fail_in = |config: &Config, entry: &str| {
        environment.set("APP_NOTIFY_TOKEN", format!("ref+pass://{entry}"));
        let error = config.get("notify.token").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Pass);
        assert_eq!(error.key(), "notify.token");
        assert_eq!(error.entry(), Some(OsStr::new(entry)));
        assert!(error.message().starts_with(&format!("cannot read `notify.token` from the pass entry \"{entry}\": ")));
        assert!(error.message().ends_with(error.reason().unwrap()));
        error
    };
    let fail = |entry: &str| fail_in(&config, entry);
    let error = fail("missing/x");
    assert_eq!(error.pass_failure(), Some(PassFailure::Failed));
    let program = fake_pass().display();
    assert_eq!(
        error.reason(),
        Some(&*format!("\"{program}\" exited with status 1: Error: missing/x is not in the password store."))
    );
    // What pass wrote is one line in the message: its control characters are spaces.
    let error = fail("missing/\x1b[31mred\t");
    assert_eq!(
        error.reason(),
        Some(&*format!("\"{program}\" exited with status 1: Error: missing/ [31mred  is not in the password store."))
    );
    let error = fail("app/killed");
    assert_eq!(error.pass_failure(), Some(PassFailure::Failed));
    assert_eq!(error.reason(), Some(&*format!("\"{program}\" was stopped by signal 9")));
    let error = fail("app/latin1");
    assert_eq!(error.pass_failure(), Some(PassFailure::NotUtf8));
    assert_eq!(error.reason(), Some(&*format!("what \"{program}\" wrote is not UTF-8")));
    // The program is killed at the timeout, also while a process it started holds its output open.
    let started = Instant::now();
    let error = fail_in(&impatient, "app/slow");
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    assert_eq!(error.pass_failure(), Some(PassFailure::TimedOut));
    assert_eq!(error.reason(), Some(&*format!("\"{program}\" did not end within 0.3 s and was killed")));
    let missing = parse(Options { pass_program: "/nonexistent/pass".into(), ..options(&environment) });
    environment.set("APP_NOTIFY_TOKEN", "ref+pass://app/token");
    let error = missing.get("notify.token").unwrap_err();
    assert_eq!(error.pass_failure(), Some(PassFailure::NotStarted));
    assert_eq!(error.reason(), Some("cannot run \"/nonexistent/pass\": No such file or directory"));
    // Also when it closes its output and goes on; one that ends in time after that gives what it wrote.
    assert_eq!(fail_in(&impatient, "app/closes").pass_failure(), Some(PassFailure::TimedOut));
    environment.set("APP_NOTIFY_TOKEN", "ref+pass://app/lingers");
    assert_eq!(config.get("notify.token").unwrap(), text("late"));
    // A timeout past what the clock can hold is none.
    let patient = parse(Options { pass_timeout: Duration::MAX, ..options(&environment) });
    environment.set("APP_NOTIFY_TOKEN", "ref+pass://app/token");
    assert_eq!(patient.get("notify.token").unwrap(), text("secret-token"));
    // Every entry of a value is checked before pass runs for any: a value with a bad one runs nothing.
    let scratch = Scratch::new();
    let calls = scratch.dir.join("calls");
    environment.set("APP_NOTIFY_TOKEN", format!("{{ref+pass://count{}}}{{ref+pass://-x}}", calls.display()));
    assert_eq!(config.get("notify.token").unwrap_err().pass_failure(), Some(PassFailure::BadEntry));
    assert!(!calls.exists());
    // A failure of one entry fails the value; an error of pass is not kept, the next `get` runs pass again.
    environment.set("APP_NOTIFY_TOKEN", "{ref+pass://app/token}{ref+pass://missing/y}");
    assert_eq!(config.get("notify.token").unwrap_err().entry(), Some(OsStr::new("missing/y")));
    environment.set("APP_NOTIFY_TOKEN", "ref+pass://app/token");
    assert_eq!(config.get("notify.token").unwrap(), text("secret-token"));
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn an_entry_is_read_once_until_the_files_are_read_again_and_its_value_is_in_no_message() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let calls = scratch.dir.join("calls");
    let mut config = parse(options(&environment));
    environment.set("APP_NOTIFY_TOKEN", format!("ref+pass://count{}", calls.display()));
    let count = || fs::read_to_string(&calls).map_or(0, |text| text.lines().count());
    assert_eq!(count(), 0); // not when the configuration is made
    assert_eq!(config.get("notify.token").unwrap(), text("counted"));
    assert_eq!(config.get("notify.token").unwrap(), text("counted"));
    assert_eq!(count(), 1);
    // Another setting, or another value, naming the same entry reads it from what was kept.
    environment.set("APP_SERVER_HOST", format!("<{{ref+pass://count{}}}>", calls.display()));
    assert_eq!(config.get("server.host").unwrap(), text("<counted>"));
    assert_eq!(count(), 1);
    let copy = config.clone();
    assert_eq!(copy.get("notify.token").unwrap(), text("counted"));
    assert_eq!(count(), 1);
    config.reload_files().unwrap();
    assert_eq!(config.get("notify.token").unwrap(), text("counted"));
    assert_eq!(count(), 2);
    // The value is in no `Debug` output of the configuration, its state or an error.
    environment.set("APP_SERVER_HOST", "ref+pass://app/token");
    environment.set("APP_SERVER_PORT", "{ref+pass://app/token}");
    assert_eq!(config.get("server.host").unwrap(), text("secret-token"));
    for shown in [
        format!("{config:?}"),
        format!("{:?}", config.state()),
        format!("{:?}", config.set("server.port", "x")),
        format!("{:?}", config.get("server.port")),
    ] {
        assert!(!shown.contains("secret-token"), "{shown}");
    }
}

#[test]
fn persist_writes_the_references_as_given_never_what_pass_gives() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let file = scratch.write(".env", "A=1\n");
    let options = Options {
        persisted: ["server.host".to_owned()].into(),
        pass_program: "/nonexistent/pass".into(),
        ..with_files(&environment, &[&file])
    };
    let mut config = parse(options);
    let value = "postgres://app:{ref+pass://db/app}@db.local/{{ref+pass://x}";
    assert_eq!(config.persist("server.host", value, None).unwrap(), text(value));
    assert_eq!(fs::read_to_string(&file).unwrap(), format!("A=1\nAPP_SERVER_HOST='{value}'\n"));
    // Read again, the file gives the same references; `persist` ran no pass, and `shown` runs none.
    config.reload_files().unwrap();
    assert_eq!(config.references("server.host").unwrap(), ["db/app"]);
    assert_eq!(config.shown("server.host").unwrap(), text("***"));
    config.persist("server.host", "ref+pass://db/other", None).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "A=1\nAPP_SERVER_HOST=ref+pass://db/other\n");
    assert_eq!(config.references("server.host").unwrap(), ["db/other"]);
    // A reference written wrongly is not written.
    let error = config.persist("server.host", "{ref+pass://db", None).unwrap_err();
    assert_eq!(error.pass_failure(), Some(PassFailure::Unclosed));
    assert_eq!(fs::read_to_string(&file).unwrap(), "A=1\nAPP_SERVER_HOST=ref+pass://db/other\n");
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn the_two_forms_pass_through_a_shell_unquoted() {
    // An env var set in a shell as people write it, without quotes: bash and fish leave both forms as they are.
    let scratch = Scratch::new();
    let out = scratch.dir.join("out");
    let line = "APP_SERVER_HOST=ref+pass://app/token APP_NOTIFY_TOKEN=a{ref+pass://app/crlf}b";
    for shell in ["sh", "bash", "fish"] {
        let Ok(path) = which(shell) else { continue };
        let script = match shell {
            "fish" => format!(
                "env {line} sh -c 'printf \"%s\\n%s\\n\" \"$APP_SERVER_HOST\" \"$APP_NOTIFY_TOKEN\"' > {}",
                out.display()
            ),
            _ => format!(
                "{line} sh -c 'printf \"%s\\n%s\\n\" \"$APP_SERVER_HOST\" \"$APP_NOTIFY_TOKEN\"' > {}",
                out.display()
            ),
        };
        let status = std::process::Command::new(&path)
            .arg("-c")
            .arg(&script)
            .stdin(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{shell}");
        assert_eq!(fs::read_to_string(&out).unwrap(), "ref+pass://app/token\na{ref+pass://app/crlf}b\n", "{shell}");
    }
}

/// A program on `PATH`.
fn which(name: &str) -> Result<PathBuf, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|candidate| candidate.is_file()).ok_or(())
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn a_fragment_takes_a_line_by_its_number_or_a_field_by_its_name() {
    let environment = FakeEnvironment::default();
    let config = parse(options(&environment));
    let get = |value: &str| {
        environment.set("APP_SERVER_HOST", value);
        config.get("server.host")
    };
    for (value, expected) in [
        ("ref+pass://app/fields#1", "pw"),
        ("ref+pass://app/fields#2", "username: sky"),
        ("ref+pass://app/fields#5", ""), // an empty line that is there
        ("ref+pass://app/crlf#2", "second line"),
        ("ref+pass://app/fields#username", "sky"),    // the first of two
        ("ref+pass://app/fields#url", "https://x:1"), // a tab after the colon, a colon in the value
        ("ref+pass://app/fields#empty", ""),
        ("ref+pass://app/fields#user name", "spaced"),
        ("{ref+pass://app/fields#username}@{ref+pass://app/fields#1}/{ref+pass://app/token}", "sky@pw/secret-token"),
        ("ref+pass://app/empty#1", ""),
        // Split at the last `#`: an entry with a `#` in its name is written with a fragment of its own.
        ("ref+pass://a#b#1", "2|a#b"),
        ("{ref+pass://a#b#1}", "2|a#b"),
    ] {
        assert_eq!(get(value).unwrap(), text(expected), "{value}");
    }
    environment.set("APP_SERVER_HOST", "{ref+pass://app/fields#username}{ref+pass://a#b#1}");
    assert_eq!(config.references("server.host").unwrap(), ["app/fields#username", "a#b#1"]);
    // A line past the end, or a field the entry does not have: an error of its own, with none of the entry in it.
    for (value, failure, fragment, reason) in [
        ("ref+pass://app/token#3", PassFailure::NoLine, "3", "it has no line 3"),
        ("ref+pass://app/fields#password", PassFailure::NoField, "password", "it has no field \"password\""),
        ("ref+pass://app/fields#Username", PassFailure::NoField, "Username", "it has no field \"Username\""),
        ("ref+pass://app/first-is-field#username", PassFailure::NoField, "username", "it has no field \"username\""),
        ("ref+pass://app/empty#2", PassFailure::NoLine, "2", "it has no line 2"),
    ] {
        let error = get(value).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Pass, "{value}");
        assert_eq!(error.pass_failure(), Some(failure), "{value}");
        assert_eq!(error.fragment(), Some(fragment), "{value}");
        assert_eq!(error.reason(), Some(reason), "{value}");
        let entry = error.entry().unwrap().to_str().unwrap().to_owned();
        assert_eq!(error.message(), format!("cannot read `server.host` from the pass entry \"{entry}\": {reason}"));
        for secret in ["secret-token", "second line", "pw", "sky", "username: first"] {
            assert!(!format!("{error:?}").contains(secret), "{value}: {error:?}");
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "runs a program, which Miri cannot")]
fn an_entry_is_read_once_whatever_lines_are_taken_of_it() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let calls = scratch.dir.join("calls");
    let config = parse(options(&environment));
    let entry = format!("count{}", calls.display());
    environment.set("APP_SERVER_HOST", format!("{{ref+pass://{entry}#1}}{{ref+pass://{entry}#2}}"));
    assert_eq!(config.get("server.host").unwrap_err().pass_failure(), Some(PassFailure::NoLine));
    environment.set("APP_SERVER_HOST", format!("{{ref+pass://{entry}}}-{{ref+pass://{entry}#1}}"));
    assert_eq!(config.get("server.host").unwrap(), text("counted-counted"));
    assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 1);
}

#[test]
fn a_fragment_that_is_no_line_number_or_field_is_refused_without_running_pass() {
    let environment = FakeEnvironment::default();
    let mut config = parse(Options { pass_program: "/nonexistent/pass".into(), ..options(&environment) });
    for (value, entry, fragment) in [
        ("ref+pass://app/x#", "app/x", ""),
        ("ref+pass://app/x#0", "app/x", "0"),
        ("ref+pass://app/x#01", "app/x", "01"),
        ("ref+pass://app/x#99999999999999999999999", "app/x", "99999999999999999999999"),
        ("a{ref+pass://a#b#}", "a#b", ""),
    ] {
        environment.set("APP_NOTIFY_TOKEN", value);
        let error = config.get("notify.token").unwrap_err();
        assert_eq!(error.pass_failure(), Some(PassFailure::BadFragment), "{value}");
        assert_eq!((error.entry(), error.fragment()), (Some(OsStr::new(entry)), Some(fragment)), "{value}");
        assert_eq!(
            error.reason(),
            Some(&*format!(
                "`#{fragment}` is no line number or field (it is empty, 0, a number beginning with 0, or too large)"
            ))
        );
        let problems = config.problems();
        assert_eq!((problems.len(), problems[0].failure), (1, Some(PassFailure::BadFragment)), "{value}");
        assert_eq!(problems[0].reason.as_deref(), error.reason());
    }
    // The entry is checked as well, without its fragment.
    environment.set("APP_NOTIFY_TOKEN", "ref+pass://#1");
    let error = config.get("notify.token").unwrap_err();
    assert_eq!((error.pass_failure(), error.entry()), (Some(PassFailure::BadEntry), Some(OsStr::new(""))));
    environment.remove("APP_NOTIFY_TOKEN");
    let error = config.set("notify.token", "ref+pass://x#0").unwrap_err();
    assert_eq!(error.pass_failure(), Some(PassFailure::BadFragment));
    // A setting's value with a fragment is still a reference for `shown` and `persist`.
    config.set("notify.token", "ref+pass://db/app#username").unwrap();
    assert_eq!(config.shown("notify.token").unwrap(), text("***"));
    assert_eq!(config.references("notify.token").unwrap(), ["db/app#username"]);
}

#[test]
fn with_references_off_the_text_is_as_written_and_pass_never_runs() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    // Every reference names an entry the fake pass would record a run of.
    let calls = scratch.dir.join("calls");
    let whole = format!("ref+pass://count{}", calls.display());
    let inside = format!("x{{ref+pass://count{}#username}}y {{{{ref+pass://z}}", calls.display());
    let defaults = format!("[server]\nhost = \"{whole}\"\nport = 1\n\n[notify]\ntoken = \"{{ref+pass://\"\n");
    let file = scratch.write(".env", format!("APP_NOTIFY_TOKEN='{inside}'\n"));
    let given = Options {
        pass_references: false,
        persisted: ["notify.token".to_owned()].into(),
        secret: ["server.host".to_owned()].into(),
        ..with_files(&environment, &[&file])
    };
    // Defaults that hold such text load, and give it as it is.
    let mut config = Config::parse(&defaults, given, "defaults").unwrap();
    assert_eq!(config.get("server.host").unwrap(), text(&whole));
    assert_eq!(config.get("notify.token").unwrap(), text(&inside)); // the `{{` kept too
    assert_eq!(config.path("notify.token").unwrap(), PathBuf::from(&inside));
    // Masked only as a secret, references none, problems none.
    assert_eq!(config.shown("server.host").unwrap(), text("***"));
    assert_eq!(config.shown("notify.token").unwrap(), text(&inside));
    assert!(config.references("notify.token").unwrap().is_empty());
    assert!(config.problems().is_empty());
    // An unclosed brace, a bad entry and a bad fragment are text to `set`, `persist` and the user's files.
    for value in ["{ref+pass://x", "ref+pass://-x", "ref+pass://x#0"] {
        config.set("notify.token", value).unwrap();
        assert_eq!(config.get("notify.token").unwrap(), text(value));
        config.unset("notify.token").unwrap();
        config.persist("notify.token", value, None).unwrap();
        assert_eq!(config.get("notify.token").unwrap(), text(value));
        environment.set("APP_SERVER_HOST", value);
        assert_eq!(config.get("server.host").unwrap(), text(value));
    }
    let user = scratch.write("user.toml", "[notify]\ntoken = \"{ref+pass://x\"\n");
    let off = Options { pass_references: false, user_files: vec![user], ..options(&environment) };
    assert_eq!(parse(off).get("notify.token").unwrap(), text("{ref+pass://x"));
    // A setting that is not text gives the same conversion error as with references on.
    environment.set("APP_SERVER_PORT", "ref+pass://x");
    assert_eq!(config.get("server.port").unwrap_err().kind(), ErrorKind::InvalidValue);
    assert!(!calls.exists(), "pass was run");
}
