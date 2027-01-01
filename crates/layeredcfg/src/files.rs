//! Reading and writing files, and paths.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use crate::{Environment, Error, ErrorKind, Result, sys};

/// An error of the system as the C library says it ("No such file or directory"), without Rust's "(os error 2)".
pub(crate) fn os_message(error: &io::Error) -> String {
    let message = error.to_string();
    match error.raw_os_error() {
        Some(code) => message.strip_suffix(&format!(" (os error {code})")).unwrap_or(&message).to_owned(),
        None => message,
    }
}

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>> {
    if !path.is_file() {
        return Err(Error::new(ErrorKind::Io, "", format!("cannot read \"{}\": not a file", path.display())));
    }
    fs::read(path).map_err(|error| {
        Error::new(ErrorKind::Io, "", format!("cannot read \"{}\": {}", path.display(), os_message(&error)))
    })
}

/// Six letters and digits, different for each file written at the same time (as mkstemp's XXXXXX).
fn spare_suffix() -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    let mut n = hasher.finish();
    (0..6)
        .map(|_| {
            #[allow(clippy::cast_possible_truncation)] // less than the number of letters
            let letter = LETTERS[(n % LETTERS.len() as u64) as usize];
            n /= LETTERS.len() as u64;
            char::from(letter)
        })
        .collect()
}

/// The file a path names, through symbolic links, also those whose target does not exist yet.
fn link_target(given: &Path) -> PathBuf {
    if let Ok(target) = sys::canonicalize(given) {
        return target;
    }
    let mut path = given.to_path_buf();
    for _ in 0..40 {
        let Ok(link) = fs::read_link(&path) else { break };
        path = match path.parent() {
            Some(directory) => directory.join(link),
            None => link,
        };
    }
    path
}

/// Written beside the file and put in its place at once, so that a write that fails halfway leaves the old file whole.
/// What it keeps of the old file's permissions is the system's to say (`sys::create_spare`, `sys::keep_permissions`).
pub(crate) fn replace_file(given: &Path, text: &[u8]) -> Result<()> {
    let path = link_target(given);
    let old = fs::metadata(&path).ok();
    // A name of its own, so that writers at the same time do not write into one another's.
    let (spare, mut file) = loop {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".writing-{}", spare_suffix()));
        let spare = PathBuf::from(name);
        match sys::create_spare(&spare) {
            Ok(file) => break (spare, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(Error::new(
                    ErrorKind::Io,
                    "",
                    format!("cannot write beside \"{}\": {}", path.display(), os_message(&error)),
                ));
            }
        }
    };
    let written = file
        .write_all(text)
        .and_then(|()| file.sync_all())
        .and_then(|()| old.as_ref().map_or(Ok(()), |old| sys::keep_permissions(&file, old)));
    drop(file);
    if let Err(error) = written.and_then(|()| fs::rename(&spare, &path)) {
        let _ = fs::remove_file(&spare);
        return Err(Error::new(
            ErrorKind::Io,
            "",
            format!("cannot write \"{}\": {}", path.display(), os_message(&error)),
        ));
    }
    Ok(())
}

/// `~` and `~user` at the start made the home directory, as Python's os.path.expanduser makes them (`sys::home`).
/// Unlike Python, an empty home expands nothing (Python makes `~/x` `/x`).
pub(crate) fn expand_user(text: &[u8], environment: &Environment) -> PathBuf {
    let as_is = || PathBuf::from(sys::os_string(text.to_vec()));
    if text.first() != Some(&b'~') {
        return as_is();
    }
    let end = text.iter().position(|&c| sys::is_separator(c)).unwrap_or(text.len());
    let Some(mut home) = sys::home(&text[1..end], environment).filter(|home| !home.is_empty()) else {
        return as_is();
    };
    home.extend_from_slice(&text[end..]);
    PathBuf::from(sys::os_string(home))
}

/// `..` and `.` taken out of an absolute path as written, without looking at the file system.
fn lexically_normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The first directory from `start` upwards that has a regular file `name`, and that file.
pub fn find_upward(name: impl AsRef<Path>, start: impl AsRef<Path>) -> Option<PathBuf> {
    let name = name.as_ref();
    let mut directory = lexically_normal(&std::path::absolute(start.as_ref()).ok()?);
    loop {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if !directory.pop() {
            return None;
        }
    }
}
