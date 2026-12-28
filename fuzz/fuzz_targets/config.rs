//! Defaults and values: any TOML text is read or refused without a panic, and so is any value for each setting, from
//! every layer, and the value as a user's TOML file; the reading of references to pass in the value holds what it
//! promises (fragments and the lines they take included), and pass is never run. The input is the TOML text, a NUL,
//! then the value.
#![no_main]

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;

use layeredcfg::reference::{self, Part, Pick, Unclosed};
use layeredcfg::{Config, Environment, Options, Raw, Value};
use libfuzzer_sys::fuzz_target;

/// What the reading of a reference promises: the entry and the fragment are the reference, split at its last `#`;
/// a line number has only ASCII digits, the first not 0. What it takes of an output, with the text as the output, is
/// one line of it.
fn check_target(written: &str, output: &str) {
    let Ok(target) = reference::target(written) else {
        let fragment = written.rsplit_once('#').map(|(_, fragment)| fragment);
        assert!(fragment.is_some_and(|f| f.is_empty() || f.starts_with('0') || f.bytes().all(|c| c.is_ascii_digit())));
        return;
    };
    match target.fragment {
        None => assert_eq!((target.entry, target.pick), (written, Pick::Line(1))),
        Some(fragment) => {
            assert_eq!(format!("{}#{fragment}", target.entry), written);
            assert!(!fragment.contains('#'));
            match target.pick {
                Pick::Line(number) => assert_eq!(number.to_string(), fragment),
                Pick::Field(field) => assert!(field == fragment && !field.bytes().all(|c| c.is_ascii_digit())),
            }
        }
    }
    for pick in [target.pick, Pick::Line(1), Pick::Line(2), Pick::Field(written)] {
        if let Some(taken) = reference::pick(output, pick) {
            assert!(!taken.contains('\n') && output.contains(taken));
        }
    }
}

/// What the reading of references promises: the pieces are the text in order, each a reference or text between
/// them with `{{ref+pass://` made `{ref+pass://`; an error points at a `{ref+pass://` no `}` follows.
fn check_references(text: &str) {
    match reference::split(text) {
        Ok(parts) => {
            if let Some(entry) = text.strip_prefix(reference::WHOLE) {
                check_target(entry, text);
                assert_eq!(parts, [Part::Reference(entry)]);
                return;
            }
            // Written back, with each reference in braces and each opening of the text doubled, it is the text.
            let mut back = String::new();
            for part in &parts {
                match part {
                    Part::Reference(entry) => {
                        check_target(entry, text);
                        assert!(!entry.contains('}'));
                        back.push_str(reference::OPEN);
                        back.push_str(entry);
                        back.push('}');
                    }
                    Part::Text(piece) => {
                        assert!(!piece.is_empty());
                        back.push_str(&piece.replace(reference::OPEN, "{{ref+pass://"));
                    }
                }
            }
            assert_eq!(back, text);
            if !text.contains(reference::OPEN) {
                assert!(parts.iter().all(|part| matches!(part, Part::Text(_))));
            }
        }
        Err(Unclosed(at)) => {
            assert!(text[at..].starts_with(reference::OPEN));
            assert!(!text[at..].contains('}'));
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let (toml, value) = match data.iter().position(|&c| c == 0) {
        Some(nul) => (&data[..nul], &data[nul + 1..]),
        None => (data, &b""[..]),
    };
    let Ok(toml) = std::str::from_utf8(toml) else { return };
    // `~name` in a path is looked up in the password database, which may go over the network (LDAP, NIS): not
    // for every run. `~` and `~/` take `HOME` from the environment, here the value itself.
    let looks_up_a_user = value.first() == Some(&b'~') && value.get(1).is_some_and(|&c| c != b'/');
    if let Ok(text) = std::str::from_utf8(value) {
        check_references(text);
    }
    let given = value.to_vec();
    // Every name has the value. A value that refers to pass is never asked for, so pass is never run; were it, a
    // program that is not there would fail the assertions below.
    let options = Options {
        prefix: "F_".to_owned(),
        environment: Environment::new(move |_| Some(OsString::from_vec(given.clone()))),
        pass_program: "/nonexistent/layeredcfg-fuzz-pass".into(),
        ..Options::default()
    };
    let Ok(mut config) = Config::parse(toml, options, "fuzz") else { return };
    // The value as one of the user's TOML files, whose settings are then those of the defaults' types.
    if let Ok(user) = std::str::from_utf8(value)
        && config.set_user_text(user, Path::new("fuzz")).is_ok()
    {
        for key in config.keys().to_vec() {
            if matches!(config.source(&key), Ok(layeredcfg::Source::User)) && refers_to_none(&config, &key) {
                assert!(config.get(&key).is_ok());
            }
        }
    }
    let _ = config.problems();
    for key in config.keys().to_vec() {
        let _ = config.shown(&key);
        if refers_to_none(&config, &key) {
            let _ = config.get(&key);
            if !looks_up_a_user {
                let _ = config.path(&key);
            }
        } else {
            assert_eq!(config.shown(&key).ok(), Some(Value::Str("***".to_owned())));
        }
        let _ = config.cast(&key, Raw::Text(OsString::from_vec(value.to_vec())));
        if config.set(&key, Raw::Text(OsString::from_vec(value.to_vec()))).is_ok() && refers_to_none(&config, &key) {
            assert!(config.get(&key).is_ok());
        }
    }
    let _ = config.overrides();
});

/// Whether a setting's value refers to no entry of pass (or cannot be read, so that nothing would run pass either).
fn refers_to_none(config: &Config, key: &str) -> bool {
    config.references(key).map_or(true, |entries| entries.is_empty())
}
