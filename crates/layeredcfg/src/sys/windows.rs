//! Windows.

use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::Environment;

/// Bytes as the system's text: UTF-8 as it is, and a lone surrogate encoded as UTF-8 encodes the others (WTF-8, which
/// `OsStr::as_encoded_bytes` gives) back to it. A byte that begins neither becomes a lone surrogate of its own, U+DC80
/// to U+DCFF as Python's surrogateescape makes it, so that text that was not UTF-8 is still no valid text.
#[allow(clippy::needless_pass_by_value)] // as the other systems take it, which keep the bytes
pub(crate) fn os_string(bytes: Vec<u8>) -> OsString {
    let mut wide = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(rest) = bytes.get(at..).filter(|rest| !rest.is_empty()) {
        let (length, code) = decode(rest).unwrap_or((1, 0xDC00 | u32::from(rest[0])));
        match char::from_u32(code) {
            Some(c) => wide.extend_from_slice(c.encode_utf16(&mut [0; 2])),
            None => wide.extend(u16::try_from(code).ok()), // a surrogate, below U+10000
        }
        at += length;
    }
    OsString::from_wide(&wide)
}

/// The first code point of `bytes`, a surrogate too, and how many bytes it takes; nothing when they begin none.
fn decode(bytes: &[u8]) -> Option<(usize, u32)> {
    let first = *bytes.first()?;
    let (length, start, least) = match first {
        0x00..=0x7F => return Some((1, u32::from(first))),
        0xC2..=0xDF => (2, u32::from(first & 0x1F), 0x80),
        0xE0..=0xEF => (3, u32::from(first & 0x0F), 0x800),
        0xF0..=0xF4 => (4, u32::from(first & 0x07), 0x1_0000),
        _ => return None,
    };
    let rest = bytes.get(1..length)?;
    if !rest.iter().all(|&byte| byte & 0xC0 == 0x80) {
        return None;
    }
    let code = rest.iter().fold(start, |code, &byte| code << 6 | u32::from(byte & 0x3F));
    (least..=0x10_FFFF).contains(&code).then_some((length, code))
}

/// Whether a byte ends the user's name in `~user\...`.
pub(crate) fn is_separator(byte: u8) -> bool {
    byte == b'\\' || byte == b'/'
}

/// The home directory of `~` (an empty `user`) or `~user`, as Python's ntpath.expanduser finds it: USERPROFILE in
/// `environment`, else HOMEDRIVE and HOMEPATH. Another user than USERNAME has the directory of that name beside it,
/// when the home's own name is USERNAME, and none otherwise.
pub(crate) fn home(user: &[u8], environment: &Environment) -> Option<Vec<u8>> {
    let get = |name: &str| environment.get(name.as_ref()).map(OsString::into_encoded_bytes);
    let mut home = get("USERPROFILE").or_else(|| {
        let path = get("HOMEPATH")?;
        let mut home = get("HOMEDRIVE").unwrap_or_default();
        home.extend(path);
        Some(home)
    })?;
    let current = get("USERNAME");
    if !user.is_empty() && current.as_deref() != Some(user) {
        let drive = if home.get(1) == Some(&b':') { 2 } else { 0 };
        let name = home.iter().rposition(|&byte| is_separator(byte)).map_or(0, |at| at + 1).max(drive);
        if current.as_deref() != Some(&home[name..]) {
            return None;
        }
        home.truncate(name);
        home.extend_from_slice(user);
    }
    Some(home)
}

/// A new file, for writing. It takes the access its directory gives, as every new file does.
pub(crate) fn create_spare(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Nothing of the old file's is kept: who may use a file is its directory's to say, and a file marked read-only cannot
/// be replaced.
#[allow(clippy::unnecessary_wraps)] // as the other systems give it
pub(crate) fn keep_permissions(_file: &File, _old: &Metadata) -> io::Result<()> {
    Ok(())
}

/// The path of a file that is no link, with the links of its directories followed: an error for a link, which the caller
/// follows itself. The file's own name is not looked up, since a writer may be replacing the file just then, and Windows
/// names a file replaced while it is open under `\$Extend\$Deleted`. Without the `\\?\` that makes a path on a drive
/// verbatim, so that a message shows it as people write it.
pub(crate) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let directory = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let directory = fs::canonicalize(directory)?;
    let directory = match directory.as_os_str().as_encoded_bytes().strip_prefix(br"\\?\") {
        Some(rest) if rest.get(1) == Some(&b':') => PathBuf::from(os_string(rest.to_vec())),
        _ => directory,
    };
    Ok(directory.join(name))
}

/// Whether two paths are the same file, the case of their letters aside, as Windows's file systems have it.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (canonicalize(a), canonicalize(b)) {
        (Ok(a), Ok(b)) => a.as_os_str().as_encoded_bytes().eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes()),
        _ => false,
    }
}

/// Windows has no signals.
pub(crate) fn signal(_status: ExitStatus) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    // A test fails by panicking.
    #![allow(clippy::unwrap_used)]

    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;

    use super::{home, os_string};
    use crate::Environment;

    fn environment(values: &[(&str, &str)]) -> Environment {
        let values: BTreeMap<OsString, OsString> = values.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect();
        Environment::new(move |name| values.get(name).cloned())
    }

    fn home_of(user: &str, values: &[(&str, &str)]) -> Option<String> {
        home(user.as_bytes(), &environment(values)).map(|home| String::from_utf8(home).unwrap())
    }

    #[test]
    fn the_home_is_found_as_python_finds_it() {
        let profile = [("USERPROFILE", r"C:\Users\me"), ("USERNAME", "me"), ("HOMEDRIVE", "D:"), ("HOMEPATH", r"\h")];
        assert_eq!(home_of("", &profile).as_deref(), Some(r"C:\Users\me"));
        assert_eq!(home_of("me", &profile).as_deref(), Some(r"C:\Users\me"));
        assert_eq!(home_of("bob", &profile).as_deref(), Some(r"C:\Users\bob"));
        assert_eq!(home_of("", &profile[1..]).as_deref(), Some(r"D:\h"));
        assert_eq!(home_of("", &[("HOMEPATH", r"\h")]).as_deref(), Some(r"\h"));
        assert_eq!(home_of("", &[("HOMEDRIVE", "D:")]), None);
        // A home not named after the user says nothing of where another user's is.
        assert_eq!(home_of("bob", &[("USERPROFILE", r"C:\Profiles\x"), ("USERNAME", "me")]), None);
        assert_eq!(home_of("bob", &[("USERPROFILE", r"C:\Users\me")]), None);
        assert_eq!(home_of("bob", &[("USERPROFILE", "C:me"), ("USERNAME", "me")]).as_deref(), Some("C:bob"));
    }

    #[test]
    fn bytes_are_the_text_they_encode_and_others_lone_surrogates() {
        assert_eq!(os_string("café €𝄞".as_bytes().to_vec()), OsString::from("café €𝄞"));
        let lone = OsString::from_wide(&[0x61, 0xD800, 0x62]);
        assert_eq!(os_string(lone.as_encoded_bytes().to_vec()), lone);
        assert_eq!(os_string(b"caf\xE9".to_vec()), OsString::from_wide(&[0x63, 0x61, 0x66, 0xDCE9]));
        // Overlong, past U+10FFFF, cut short.
        assert_eq!(os_string(b"\xC0\x80".to_vec()), OsString::from_wide(&[0xDCC0, 0xDC80]));
        assert_eq!(os_string(b"\xF4\x90\x80\x80".to_vec()).len(), 4 * 3);
        assert_eq!(os_string(b"\xE2\x82".to_vec()), OsString::from_wide(&[0xDCE2, 0xDC82]));
    }
}
