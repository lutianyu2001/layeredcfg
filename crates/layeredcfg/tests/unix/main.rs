//! What only a Unix system has: file modes, symbolic links, the home in HOME and the password database, and pass,
//! which a shell script stands in for.
#![cfg(unix)]
// The helpers of the tests fail the test they are called from by panicking, as the tests do.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../common/mod.rs"]
mod common;
mod config;
mod pass;
