//! The lines of a source, each with exactly its line ending.
//!
//! A line ends at `\n`, at `\r\n` or at a `\r` that no `\n` follows, so a
//! note saved with any of the three conventions splits into the same lines,
//! and the lines of a source concatenate back to it byte for byte. Every
//! reader of a whole note, in this crate and in the desktop, that classifies
//! its lines walks them with [`of`].

/// The lines of `source`, each ending with its own line ending; the last line
/// has none when `source` does not end with one.
pub fn of(source: &str) -> impl Iterator<Item = &str> + Clone {
    std::iter::successors(first(source), |&(_, rest)| first(rest)).map(|(line, _)| line)
}

/// `line` without exactly its line ending: `\n`, `\r\n` or `\r`.
pub fn without_ending(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// The line ending `line` ends with: `\n`, `\r\n`, `\r` or nothing.
pub fn ending(line: &str) -> &str {
    line.get(without_ending(line).len()..).unwrap_or_default()
}

/// The first line of `source`, with its ending, and the rest of `source`
/// after it; `None` when `source` is empty.
pub(crate) fn first(source: &str) -> Option<(&str, &str)> {
    if source.is_empty() {
        return None;
    }
    let bytes = source.as_bytes();
    let end = match bytes.iter().position(|byte| matches!(byte, b'\n' | b'\r')) {
        Some(at)
            if bytes.get(at) == Some(&b'\r') && bytes.get(at.saturating_add(1)) == Some(&b'\n') =>
        {
            at.saturating_add(2)
        }
        Some(at) => at.saturating_add(1),
        None => bytes.len(),
    };
    debug_assert!(end > 0, "a line of a non-empty source is not empty");
    // Every ending is ASCII, so `end` is a character boundary.
    Some(source.split_at(end))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_ending_ends_a_line_and_the_pieces_rebuild_the_source() {
        let source = "a\nb\r\nc\rd\r\r\ne";
        let lines: Vec<&str> = super::of(source).collect();
        assert_eq!(lines, vec!["a\n", "b\r\n", "c\r", "d\r", "\r\n", "e"]);
        assert_eq!(lines.concat(), source);
        let bare: Vec<&str> = lines
            .iter()
            .map(|line| super::without_ending(line))
            .collect();
        assert_eq!(bare, vec!["a", "b", "c", "d", "", "e"]);
        assert_eq!(super::of("").count(), 0);
        assert_eq!(super::of("\n").collect::<Vec<_>>(), vec!["\n"]);
    }
}
