//! Entries read from pass, the standard Unix password manager: what `pass show <entry>` writes.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::PassFailure;
use crate::files::os_message;

/// How often the program is asked whether it has ended, once its output is closed.
const POLL: Duration = Duration::from_millis(5);

/// Why an entry could not be read, as the message of the error says it after the entry.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) kind: PassFailure,
    pub(crate) reason: String,
}

impl Failure {
    fn new(kind: PassFailure, reason: impl Into<String>) -> Self {
        Failure { kind, reason: reason.into() }
    }
}

/// Whether pass may be given `entry` as the name of an entry: not empty, not taken for an option, one line, no NUL.
pub(crate) fn valid_entry(entry: &[u8]) -> bool {
    entry.first().is_some_and(|&c| c != b'-') && !entry.iter().any(|&c| matches!(c, 0 | b'\n' | b'\r'))
}

pub(crate) const BAD_ENTRY: &str =
    "no entry has such a name (empty, beginning with '-', or with a NUL or a line break)";

/// The entries read so far, by their names, for the life of a configuration. Its clones start with what it has.
#[derive(Default)]
pub(crate) struct Cache(Mutex<BTreeMap<OsString, String>>);

impl Cache {
    pub(crate) fn get(&self, entry: &OsStr) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(entry).cloned()
    }

    pub(crate) fn insert(&self, entry: &OsStr, value: String) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(entry.to_owned(), value);
    }

    pub(crate) fn clear(&mut self) {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner).clear();
    }
}

impl Clone for Cache {
    fn clone(&self) -> Self {
        Cache(Mutex::new(self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()))
    }
}

/// What `<program> show <entry>` writes to its standard output, all of it, which must be UTF-8. It is run
/// with its standard input closed and its output captured, the entry given as one argument (no shell), and killed when
/// it has not ended within `timeout`.
pub(crate) fn read(program: &OsStr, entry: &OsStr, timeout: Duration) -> Result<String, Failure> {
    if !valid_entry(entry.as_encoded_bytes()) {
        return Err(Failure::new(PassFailure::BadEntry, BAD_ENTRY));
    }
    let name = Path::new(program).display().to_string();
    // A timeout past what an `Instant` can hold is none at all.
    let deadline = Instant::now().checked_add(timeout);
    let mut child = Command::new(program)
        .arg("show")
        .arg(entry)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            Failure::new(PassFailure::NotStarted, format!("cannot run \"{name}\": {}", os_message(&error)))
        })?;
    let output = match collect(&mut child, deadline) {
        Ok(output) => output,
        Err(failure) => {
            stop(&mut child);
            return Err(failure.unwrap_or_else(|| timed_out(&name, timeout)));
        }
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if deadline.is_none_or(|deadline| Instant::now() < deadline) => {
                let left = deadline.map_or(POLL, |deadline| deadline.saturating_duration_since(Instant::now()));
                thread::sleep(POLL.min(left));
            }
            Ok(None) => {
                stop(&mut child);
                return Err(timed_out(&name, timeout));
            }
            Err(error) => {
                stop(&mut child);
                return Err(Failure::new(
                    PassFailure::Failed,
                    format!("cannot wait for \"{name}\": {}", os_message(&error)),
                ));
            }
        }
    };
    let (stdout, stderr) = output;
    if !status.success() {
        // One line for a message: a control character (a line break, an escape sequence's ESC) is a space.
        let said: String =
            String::from_utf8_lossy(&stderr).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let said = said.trim();
        let ended = ended(&name, status);
        return Err(Failure::new(
            PassFailure::Failed,
            if said.is_empty() { ended } else { format!("{ended}: {said}") },
        ));
    }
    String::from_utf8(stdout)
        .map_err(|_| Failure::new(PassFailure::NotUtf8, format!("what \"{name}\" wrote is not UTF-8")))
}

fn timed_out(name: &str, timeout: Duration) -> Failure {
    Failure::new(
        PassFailure::TimedOut,
        format!("\"{name}\" did not end within {} s and was killed", timeout.as_secs_f64()),
    )
}

/// How the program ended: its exit status, or the signal that stopped it.
fn ended(name: &str, status: ExitStatus) -> String {
    match (status.code(), crate::sys::signal(status)) {
        (Some(code), _) => format!("\"{name}\" exited with status {code}"),
        (None, Some(signal)) => format!("\"{name}\" was stopped by signal {signal}"),
        (None, None) => format!("\"{name}\" failed"),
    }
}

/// Kill the program, and wait for it so that it leaves no zombie. A process it started may live on.
fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// All the program writes to its standard output and its standard error, each read by a thread of its own so that
/// neither pipe fills while the other is read: nothing (a failure, or `None` past the deadline) when they are not both
/// closed by `deadline`. A thread still reading then (a process the program started holds the pipe open) ends when the
/// pipe is closed; nobody waits for it.
fn collect(child: &mut Child, deadline: Option<Instant>) -> Result<(Vec<u8>, Vec<u8>), Option<Failure>> {
    let (sender, receiver) = mpsc::channel();
    let pipes: [(bool, Option<Box<dyn Read + Send>>); 2] = [
        (true, child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>)),
        (false, child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>)),
    ];
    for (is_stdout, pipe) in pipes {
        let Some(mut pipe) = pipe else { continue };
        let sender = sender.clone();
        thread::Builder::new()
            .name("layeredcfg-pass".to_owned())
            .spawn(move || {
                let mut read = Vec::new();
                let _ = pipe.read_to_end(&mut read);
                let _ = sender.send((is_stdout, read));
            })
            .map_err(|error| {
                Some(Failure::new(PassFailure::NotStarted, format!("cannot start a thread: {}", os_message(&error))))
            })?;
    }
    drop(sender);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    loop {
        let sent = match deadline {
            Some(deadline) => receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())),
            None => receiver.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match sent {
            Ok((true, read)) => stdout = read,
            Ok((false, read)) => stderr = read,
            // Every thread has sent what it read.
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok((stdout, stderr)),
            Err(mpsc::RecvTimeoutError::Timeout) => return Err(None),
        }
    }
}
