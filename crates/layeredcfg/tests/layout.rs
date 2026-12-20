//! Each system's code is in its own module under src/sys/ and the rest has none, so that a system is dropped by deleting
//! its module there and its lines in src/sys/mod.rs and Cargo.toml.

// A test fails by panicking.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

/// What names a system in a `cfg`.
const SYSTEMS: [&str; 4] = ["unix", "windows", "target_os", "target_family"];

fn lines_naming_a_system(directory: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name() != Some("sys".as_ref()) {
                lines_naming_a_system(&path, found);
            }
        } else if path.extension() == Some("rs".as_ref()) {
            for (number, line) in fs::read_to_string(&path).unwrap().lines().enumerate() {
                let code = line.split("//").next().unwrap_or_default();
                let is_cfg = ["cfg(", "cfg!(", "cfg_attr("].iter().any(|cfg| code.contains(cfg));
                if is_cfg && SYSTEMS.iter().any(|system| code.contains(system)) {
                    found.push(format!("{}:{}: {}", path.display(), number + 1, line.trim()));
                }
            }
        }
    }
}

#[test]
fn only_the_modules_of_the_systems_name_a_system() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    // The binding's too, where the workspace has it beside this crate (this crate's package alone does not).
    for directory in [package.join("src"), package.join("../layeredcfg-python/src")] {
        if directory.is_dir() {
            lines_naming_a_system(&directory, &mut found);
        }
    }
    assert!(found.is_empty(), "a system named outside src/sys/: {found:#?}");
}
