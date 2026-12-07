//! The reading of references to pass in a text value, `ref+pass://<entry>` and `{ref+pass://<entry>}`.

#![allow(clippy::unwrap_used)]

use layeredcfg::reference::{BadFragment, Part, Pick, Target, Unclosed, pick, references, split, target};

use Part::{Reference, Text};

#[test]
fn a_value_without_references_is_its_text() {
    assert_eq!(split("").unwrap(), []);
    assert_eq!(split("plain").unwrap(), [Text("plain")]);
    for text in ["{ref+pass:/x}", "{REF+PASS://x}", "{ ref+pass://x}", " ref+pass://x", "{{x}}", "}{", "ref+pass:/x"] {
        assert_eq!(split(text).unwrap(), [Text(text)], "{text}");
    }
}

#[test]
fn the_whole_value_form_is_the_rest_of_the_value_as_it_is() {
    assert_eq!(split("ref+pass://db/app").unwrap(), [Reference("db/app")]);
    assert_eq!(split("ref+pass://").unwrap(), [Reference("")]);
    assert_eq!(split("ref+pass://a{ref+pass://b}").unwrap(), [Reference("a{ref+pass://b}")]);
    assert_eq!(split("ref+pass://{ref+pass://").unwrap(), [Reference("{ref+pass://")]);
}

#[test]
fn references_inside_a_value_run_to_the_first_closing_brace() {
    assert_eq!(
        split("postgres://app:{ref+pass://db/app}@db.local/app").unwrap(),
        [Text("postgres://app:"), Reference("db/app"), Text("@db.local/app")]
    );
    assert_eq!(split("{ref+pass://a}{ref+pass://b}").unwrap(), [Reference("a"), Reference("b")]);
    assert_eq!(split("{ref+pass://}").unwrap(), [Reference("")]);
    assert_eq!(split("{ref+pass://a{b}c}").unwrap(), [Reference("a{b"), Text("c}")]);
    assert_eq!(split("{ref+pass://{ref+pass://a}}").unwrap(), [Reference("{ref+pass://a"), Text("}")]);
    assert_eq!(split("é{ref+pass://日本}ü").unwrap(), [Text("é"), Reference("日本"), Text("ü")]);
    assert_eq!(references("{ref+pass://a}-{ref+pass://b}-{ref+pass://a}").unwrap(), ["a", "b", "a"]);
}

#[test]
fn a_doubled_opening_brace_is_the_text_of_one() {
    assert_eq!(split("{{ref+pass://x}").unwrap(), [Text("{ref+pass://x}")]);
    assert_eq!(split("{{ref+pass://").unwrap(), [Text("{ref+pass://")]);
    assert_eq!(split("a{{{ref+pass://x}").unwrap(), [Text("a{"), Text("{ref+pass://x}")]);
    assert_eq!(split("{{ref+pass://a}{ref+pass://b}").unwrap(), [Text("{ref+pass://a}"), Reference("b")]);
    assert_eq!(split("{ref+pass://a}{{ref+pass://b}").unwrap(), [Reference("a"), Text("{ref+pass://b}")]);
    assert!(references("{{ref+pass://x").unwrap().is_empty());
}

#[test]
fn an_opening_without_its_closing_brace_is_an_error_saying_where() {
    assert_eq!(split("{ref+pass://x"), Err(Unclosed(0)));
    assert_eq!(split("ab{ref+pass://x"), Err(Unclosed(2)));
    assert_eq!(split("{ref+pass://a}{ref+pass://b"), Err(Unclosed(14)));
    assert_eq!(split("{{ref+pass://a}{ref+pass://b"), Err(Unclosed(15)));
    assert_eq!(references("x{ref+pass://"), Err(Unclosed(1)));
}

#[test]
fn a_fragment_is_split_off_at_the_last_hash_a_number_a_line_and_anything_else_a_field() {
    let line = |entry, fragment, number| Ok(Target { entry, fragment: Some(fragment), pick: Pick::Line(number) });
    let field = |entry, fragment| Ok(Target { entry, fragment: Some(fragment), pick: Pick::Field(fragment) });
    assert_eq!(target("db/app"), Ok(Target { entry: "db/app", fragment: None, pick: Pick::Line(1) }));
    assert_eq!(target("db/app#1"), line("db/app", "1", 1));
    assert_eq!(target("db/app#12"), line("db/app", "12", 12));
    assert_eq!(target("a#b#3"), line("a#b", "3", 3));
    assert_eq!(target("db/app#username"), field("db/app", "username"));
    assert_eq!(target("db/app#1a"), field("db/app", "1a"));
    assert_eq!(target("db/app#-1"), field("db/app", "-1"));
    assert_eq!(target("db/app#+1"), field("db/app", "+1"));
    assert_eq!(target("db/app#٣"), field("db/app", "٣")); // digits are ASCII digits
    assert_eq!(target("#1"), line("", "1", 1));
    for bad in ["x#", "x#0", "x#00", "x#01", "x#99999999999999999999999", "a#b#"] {
        assert_eq!(target(bad), Err(BadFragment), "{bad}");
    }
}

#[test]
fn a_line_is_taken_without_its_ending_and_a_field_after_the_first_line() {
    let output = "pw\r\nusername: sky\nurl:\t https://x:1\nempty:\n\nname:no-space\nusername: second\n";
    assert_eq!(pick(output, Pick::Line(1)), Some("pw"));
    assert_eq!(pick(output, Pick::Line(5)), Some(""));
    assert_eq!(pick(output, Pick::Line(7)), Some("username: second"));
    assert_eq!(pick(output, Pick::Line(8)), None);
    assert_eq!(pick(output, Pick::Line(0)), None);
    assert_eq!(pick(output, Pick::Field("username")), Some("sky"));
    assert_eq!(pick(output, Pick::Field("url")), Some("https://x:1"));
    assert_eq!(pick(output, Pick::Field("empty")), Some(""));
    assert_eq!(pick(output, Pick::Field("name")), Some("no-space"));
    assert_eq!(pick(output, Pick::Field("pw")), None);
    assert_eq!(pick(output, Pick::Field("Username")), None);
    assert_eq!(pick("username: first\n", Pick::Field("username")), None);
    // An output without a last line ending, or none at all.
    assert_eq!(pick("last", Pick::Line(1)), Some("last"));
    assert_eq!(pick("", Pick::Line(1)), Some(""));
    assert_eq!(pick("", Pick::Line(2)), None);
    assert_eq!(pick("\n", Pick::Line(1)), Some(""));
    assert_eq!(pick("\n", Pick::Line(2)), None);
    assert_eq!(pick("a\n\n", Pick::Line(2)), Some(""));
}
