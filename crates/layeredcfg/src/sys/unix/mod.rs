//! Linux, macOS and the other Unix systems.

use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::Environment;

mod passwd;
#[cfg(kani)]
mod proofs;

/// Bytes as the system's text: on Unix they are it.
pub(crate) fn os_string(bytes: Vec<u8>) -> OsString {
    OsString::from_vec(bytes)
}

/// Whether a byte ends the user's name in `~user/...`.
pub(crate) fn is_separator(byte: u8) -> bool {
    byte == b'/'
}

/// The home directory of `~` (an empty `user`) or `~user`, as Python's posixpath.expanduser finds it: `~` from HOME in
/// `environment`, else the user's entry in the password database. The slashes it ends with are taken off, but a root's.
pub(crate) fn home(user: &[u8], environment: &Environment) -> Option<Vec<u8>> {
    let mut home = if user.is_empty() {
        match environment.get("HOME".as_ref()) {
            Some(home) => Some(home.into_vec()),
            None => passwd::home(passwd::current()),
        }
    } else {
        // A name that is not UTF-8 is no user's here, as Python's `pwd` module takes only text.
        std::str::from_utf8(user).ok().and_then(|name| passwd::home_of_name(name.as_bytes()))
    }?;
    while home.len() > 1 && home.last() == Some(&b'/') {
        home.pop();
    }
    Some(home)
}

/// A new file, for writing, that only its owner may read or write until it takes the permissions it is to have.
pub(crate) fn create_spare(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

/// The written file takes the old one's permissions (read, write, execute: not set-user-ID, set-group-ID or sticky) and
/// group; when the group cannot be kept, nobody of the group the file gets may read it.
pub(crate) fn keep_permissions(file: &File, old: &Metadata) -> io::Result<()> {
    let mut mode = old.permissions().mode() & 0o777;
    if file.metadata()?.gid() != old.gid() && fchown(file, None, Some(old.gid())).is_err() {
        mode &= !0o070;
    }
    file.set_permissions(Permissions::from_mode(mode))
}

/// The path with every link followed.
pub(crate) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}

/// Whether two paths are the same file.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// The signal that stopped a program, if one did.
pub(crate) fn signal(status: ExitStatus) -> Option<i32> {
    status.signal()
}
