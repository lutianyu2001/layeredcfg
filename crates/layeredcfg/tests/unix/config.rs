//! The layers and persist where they meet file modes, links and the home as Unix has them.

use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use layeredcfg::{ErrorKind, Options};

use crate::common::*;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn persist_keeps_a_file_only_its_owner_may_read_so_and_makes_a_new_one_so() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let file = scratch.write(".env", "APP_QUOTA_RATIO=0.1\n");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let mut config = parse(DEFAULTS, options(&environment, &[&file]));
    config.persist("quota.ratio", "0.2", None).unwrap();
    assert_eq!(mode(&file), 0o600);
    let other = scratch.dir.join("new.env");
    config.persist("quota.ratio", "2", Some(&other)).unwrap();
    assert_eq!(mode(&other), 0o600);
}

#[test]
fn text_not_utf8_is_kept_as_its_bytes() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let file = scratch.write(".env.local", b"APP_SERVER_HOST=caf\xE9\n");
    let config = parse(DEFAULTS, options(&environment, &[&file]));
    assert_eq!(config.problems()[0].text.as_bytes(), b"caf\xE9");
}

#[test]
fn persist_keeps_the_permissions_but_not_the_special_bits_and_writes_no_file_it_cannot_look_at() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let file = scratch.write(".env", "APP_QUOTA_RATIO=0.1\n");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o4640)).unwrap();
    let mut config = parse(DEFAULTS, options(&environment, &[&file]));
    config.persist("quota.ratio", "0.2", None).unwrap();
    assert_eq!(mode(&file), 0o640);
    // Behind a directory that may not be looked into: an error, not a new file over whatever is there.
    let locked = scratch.write("locked/.env", "APP_QUOTA_RATIO=0.1\n");
    let directory = locked.parent().unwrap().to_path_buf();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o000)).unwrap();
    let root = fs::metadata(&locked).is_ok(); // who looks into any directory
    let refused = config.persist("quota.ratio", "0.3", Some(&locked));
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    if root {
        return;
    }
    let error = refused.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Io);
    assert!(error.message().contains("cannot read"), "{}", error.message());
    assert_eq!(Scratch::read(&locked), "APP_QUOTA_RATIO=0.1\n");
}

#[test]
fn persist_writes_a_link_target_and_keeps_the_link() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let real = scratch.write("real.env", "APP_QUOTA_RATIO=0.1\n");
    let link = scratch.dir.join(".env.local");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut config = parse(DEFAULTS, options(&environment, &[&link]));
    config.persist("quota.ratio", 0.4, None).unwrap();
    assert!(link.is_symlink());
    assert_eq!(Scratch::read(&real), "APP_QUOTA_RATIO=0.4\n");
}

#[test]
fn persist_writes_the_target_of_a_link_whose_target_is_not_there_yet() {
    let scratch = Scratch::new();
    let environment = FakeEnvironment::default();
    let link = scratch.dir.join(".env.local");
    std::os::unix::fs::symlink("real.env", &link).unwrap();
    let options = Options { write_file: Some(link.clone()), ..options(&environment, &[]) };
    let mut config = parse(DEFAULTS, options);
    config.persist("quota.ratio", "0.5", None).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(Scratch::read(&scratch.dir.join("real.env")), "APP_QUOTA_RATIO=0.5\n");
}

#[test]
fn a_home_of_slashes_or_none_is_read_as_python_reads_it() {
    let environment = FakeEnvironment::default();
    let mut config = parse(DEFAULTS, options(&environment, &[]));
    config.set("log.dir", "~/logs").unwrap();
    // An empty `HOME` expands nothing, where Python's `expanduser` makes `~/logs` `/logs`: the path stays
    // relative.
    for (home, expanded) in [("/home/someone///", "/home/someone/logs"), ("/", "/logs"), ("", "/srv/app/~/logs")] {
        environment.set("HOME", home);
        assert_eq!(config.path("log.dir").unwrap(), Path::new(expanded), "HOME={home:?}");
    }
}

#[test]
#[cfg_attr(miri, ignore = "the password database is the C library's, which Miri cannot call")]
fn without_home_and_for_a_name_the_password_database_gives_the_home() {
    use std::os::unix::ffi::OsStringExt as _;
    let environment = FakeEnvironment::default(); // no `HOME`
    let mut config = parse(DEFAULTS, options(&environment, &[]));
    let name = std::process::Command::new("id").arg("-un").output().unwrap();
    let name = String::from_utf8(name.stdout).unwrap().trim_end().to_owned();
    config.set("log.dir", "~/logs").unwrap();
    let mine = config.path("log.dir").unwrap();
    assert!(mine.is_absolute() && mine.ends_with("logs"), "{}", mine.display());
    config.set("log.dir", format!("~{name}/logs")).unwrap();
    assert_eq!(config.path("log.dir").unwrap(), mine);
    config.set("log.dir", "~root/x").unwrap();
    let root = config.path("log.dir").unwrap();
    assert!(root.is_absolute() && root.ends_with("x"), "{}", root.display());
    // No such user: as it is, relative, so joined to the root. (A value that is not UTF-8 is no string's.)
    config.set("log.dir", "~layeredcfg-no-such-user/x").unwrap();
    assert_eq!(config.path("log.dir").unwrap(), Path::new("/srv/app/~layeredcfg-no-such-user/x"));
    assert!(config.set("log.dir", OsString::from_vec(b"~r\xffot/x".to_vec())).is_err());
}
