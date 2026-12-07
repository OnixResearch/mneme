//! Markdown front matter: the YAML header a note may open with.
//!
//! The header opens with a `---` line as the note's first line and closes at
//! the first later line that is `---` or `...`. Each delimiter is at column
//! zero and followed only by ASCII spaces and tabs before its line ending, so
//! an indented `---` inside a YAML block scalar or a `---` followed by a
//! no-break space is header content. A header that never closes is not front
//! matter: the note is all body. Every reader of a Markdown note — tags,
//! links, block ids, outline, highlighting, properties and the desktop
//! preview — finds the header with these rules, and the body's fenced code
//! state starts fresh after it.

/// Whether `line` is a `---` delimiter that can open front matter.
pub fn is_opener(line: &str) -> bool {
    delimiter(line) == "---"
}

/// Whether `line` is a `---` or `...` delimiter that closes open front
/// matter.
pub fn is_closer(line: &str) -> bool {
    matches!(delimiter(line), "---" | "...")
}

/// `line` without its line ending and the ASCII spaces and tabs before it.
fn delimiter(line: &str) -> &str {
    crate::lines::without_ending(line).trim_end_matches([' ', '\t'])
}

/// The front matter of a Markdown `source`, from its opening delimiter
/// through the line ending of its closing one, and the body after it. The
/// front matter is `None`, and the body is all of `source`, when the source
/// does not open with a header that closes.
pub fn split(source: &str) -> (Option<&str>, &str) {
    match end(source).and_then(|end| source.get(..end).zip(source.get(end..))) {
        Some((header, body)) => (Some(header), body),
        None => (None, source),
    }
}

/// The byte where the body of a Markdown `source` starts after its front
/// matter, when it opens with front matter.
pub(crate) fn end(source: &str) -> Option<usize> {
    let mut lines = crate::lines::of(source);
    let first = lines.next().filter(|line| is_opener(line))?;
    let mut body_start = first.len();
    for line in lines {
        body_start = body_start.saturating_add(line.len());
        if is_closer(line) {
            return Some(body_start);
        }
    }
    None
}

/// How many of `lines` the front matter takes, both delimiters included,
/// when they open with front matter.
pub(crate) fn line_count(lines: &[&str]) -> Option<usize> {
    if !lines.first().is_some_and(|first| is_opener(first)) {
        return None;
    }
    lines
        .iter()
        .skip(1)
        .position(|line| is_closer(line))
        .map(|closer| closer.saturating_add(2))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_column_zero_delimiters_with_ascii_blank_suffixes_count() {
        let source = "---\nnotes: |\n  ---\n  ...\nkey: v\n--- \t\r\nbody\n";
        assert_eq!(
            super::split(source),
            (
                Some("---\nnotes: |\n  ---\n  ...\nkey: v\n--- \t\r\n"),
                "body\n"
            )
        );
        assert_eq!(
            super::split("---\na: b\n...\nx"),
            (Some("---\na: b\n...\n"), "x")
        );
        assert_eq!(
            super::split("---\na: b\n---\u{a0}\nx\n"),
            (None, "---\na: b\n---\u{a0}\nx\n")
        );
        assert_eq!(super::split(" ---\na\n---\n"), (None, " ---\na\n---\n"));
        assert_eq!(
            super::split("---\ra: b\r---\rbody"),
            (Some("---\ra: b\r---\r"), "body")
        );
        let lines = ["---", "a: b", "  ---", "...", "body"];
        assert_eq!(super::line_count(&lines), Some(4));
        assert_eq!(super::line_count(&["---", "a: b"]), None);
    }
}
