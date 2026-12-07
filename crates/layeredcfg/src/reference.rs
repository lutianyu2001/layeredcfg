//! References to entries of pass in a text value: the whole value `ref+pass://<entry>`, or `{ref+pass://<entry>}`
//! anywhere in it, the reference running to the first `}`; `{{ref+pass://` is the text `{ref+pass://`. A reference
//! ends in `#<line>` or `#<field>` to take a line of the entry other than the first, split off at its last `#`.

/// What a whole value that refers to pass begins with; the entry is the rest of it.
pub const WHOLE: &str = "ref+pass://";
/// What a reference inside a value begins with; it ends at the first `}` after it.
pub const OPEN: &str = "{ref+pass://";

/// A piece of a text value: text as it is, or a reference to pass (what follows `ref+pass://`, its entry and its
/// fragment) whose value takes its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Text(&'a str),
    Reference(&'a str),
}

/// A `{ref+pass://` without the `}` that closes it: where it begins, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unclosed(pub usize);

/// The pieces of a text value, in order, each a slice of it: the text between references with `{{ref+pass://` made
/// `{ref+pass://`, and the references. A value without references is its text alone (nothing for an empty one).
///
/// # Errors
///
/// [`Unclosed`] for a `{ref+pass://` that no `}` closes.
pub fn split(text: &str) -> Result<Vec<Part<'_>>, Unclosed> {
    fn push<'a>(parts: &mut Vec<Part<'a>>, piece: &'a str) {
        if !piece.is_empty() {
            parts.push(Part::Text(piece));
        }
    }
    if let Some(entry) = text.strip_prefix(WHOLE) {
        return Ok(vec![Part::Reference(entry)]);
    }
    let mut parts = Vec::new();
    // What is not yet in `parts` begins at `done`; the next reference is looked for from `at`.
    let mut done = 0;
    let mut at = 0;
    while let Some(found) = text.get(at..).and_then(|rest| rest.find(OPEN)) {
        let open = at + found;
        let after = open + OPEN.len();
        // `{{ref+pass://`, read from the left: the first `{` is dropped, the rest is text. (A `{` before it that is
        // already part of `parts` cannot be: `done` never passes the `{` of a reference.)
        if open > done && text.as_bytes()[open - 1] == b'{' {
            push(&mut parts, &text[done..open - 1]);
            done = open;
            at = after;
            continue;
        }
        let Some(close) = text[after..].find('}') else {
            return Err(Unclosed(open));
        };
        push(&mut parts, &text[done..open]);
        parts.push(Part::Reference(&text[after..after + close]));
        done = after + close + 1;
        at = done;
    }
    push(&mut parts, &text[done..]);
    Ok(parts)
}

/// The references in a value, each what follows `ref+pass://`, in order.
///
/// # Errors
///
/// As [`split`].
pub fn references(text: &str) -> Result<Vec<&str>, Unclosed> {
    Ok(split(text)?
        .into_iter()
        .filter_map(|part| match part {
            Part::Reference(entry) => Some(entry),
            Part::Text(_) => None,
        })
        .collect())
}

/// What a reference takes of its entry's output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick<'a> {
    /// A line, counted from 1.
    Line(usize),
    /// The value of the first line after the first of the form `<field>: <value>`.
    Field(&'a str),
}

/// A reference read: the entry, and what is taken of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target<'a> {
    pub entry: &'a str,
    /// What follows the last `#`, when there is one.
    pub fragment: Option<&'a str>,
    pub pick: Pick<'a>,
}

/// A fragment that is neither a line number nor a field: empty, `0`, a number beginning with `0`, or one too large.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadFragment;

/// A reference's entry and what it takes: split at the last `#`; a fragment of digits is a line number, any other a
/// field; no fragment is the first line.
///
/// # Errors
///
/// [`BadFragment`] for an empty fragment, `0`, a number beginning with `0`, or one past `usize`.
pub fn target(reference: &str) -> Result<Target<'_>, BadFragment> {
    let Some((entry, fragment)) = reference.rsplit_once('#') else {
        return Ok(Target { entry: reference, fragment: None, pick: Pick::Line(1) });
    };
    let pick = if fragment.is_empty() {
        return Err(BadFragment);
    } else if fragment.bytes().all(|c| c.is_ascii_digit()) {
        if fragment.starts_with('0') {
            return Err(BadFragment);
        }
        Pick::Line(fragment.parse().map_err(|_| BadFragment)?)
    } else {
        Pick::Field(fragment)
    };
    Ok(Target { entry, fragment: Some(fragment), pick })
}

/// What `pick` takes of an entry's output: a line without its line ending (`\n` or `\r\n`; the first line of an
/// empty output is empty), or a field's value with the spaces and tabs after its `:` taken off. Nothing for a line
/// past the end or a field the entry does not have.
#[must_use]
pub fn pick<'a>(output: &'a str, pick: Pick<'_>) -> Option<&'a str> {
    let body = output.strip_suffix('\n').unwrap_or(output);
    let mut lines = body.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line));
    match pick {
        Pick::Line(number) => lines.nth(number.checked_sub(1)?),
        Pick::Field(field) => lines.skip(1).find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name == field).then(|| value.trim_start_matches([' ', '\t']))
        }),
    }
}
