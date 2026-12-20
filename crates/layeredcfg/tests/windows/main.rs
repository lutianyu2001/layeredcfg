//! What only Windows has: the home in USERPROFILE, and paths on drives.
#![cfg(windows)]
// The helpers of the tests fail the test they are called from by panicking, as the tests do.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

#[path = "../common/mod.rs"]
mod common;
use common::*;

#[test]
fn a_path_setting_has_the_home_expanded_as_python_expands_it() {
    let environment = FakeEnvironment::default();
    environment.set("USERPROFILE", r"C:\Users\me");
    environment.set("USERNAME", "me");
    let mut config = parse(DEFAULTS, options(&environment, &[]));
    config.set("log.dir", r"~\logs").unwrap();
    assert_eq!(config.path("log.dir").unwrap(), Path::new(r"C:\Users\me\logs"));
    config.set("log.dir", "~bob/logs").unwrap();
    assert_eq!(config.path("log.dir").unwrap(), Path::new(r"C:\Users\bob\logs"));
    config.set("log.dir", r"D:\logs").unwrap();
    assert_eq!(config.path("log.dir").unwrap(), Path::new(r"D:\logs"));
    // Another user, where the home is not named after this one: as it is, joined to the root.
    environment.set("USERNAME", "someone");
    config.set("log.dir", "~bob/logs").unwrap();
    assert_eq!(config.path("log.dir").unwrap(), Path::new("/srv/app/~bob/logs"));
}
