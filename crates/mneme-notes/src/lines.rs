//! The lines of a source, each with exactly its line ending.
//!
//! A line ends at `\n`, at `\r\n` or at a `\r` that no `\n` follows, so a
//! note saved with any of the three conventions splits into the same lines,
//! and the lines of a source concatenate back to it byte for byte. Every
//! reader of a whole note, in this crate and in the desktop, that classifies
//! its lines walks them with [`of`].

/// The lines of `source`, each ending with its own line ending; the last line
/// has none when `source` does not end with one.
pub fn of(source: &str) -> Split<'_> {
    Split { rest: source }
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

/// The lines of a source; see [`of`].
#[derive(Clone, Debug)]
pub struct Split<'a> {
    rest: &'a str,
}

#[allow(unknown_lints, mutating_input_in_pure)] // `Iterator::next` steps by `&mut self`; the only state is the rest of the source
impl<'a> Iterator for Split<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        let bytes = self.rest.as_bytes();
        let end = match bytes.iter().position(|byte| matches!(byte, b'\n' | b'\r')) {
            Some(at)
                if bytes.get(at) == Some(&b'\r')
                    && bytes.get(at.saturating_add(1)) == Some(&b'\n') =>
            {
                at.saturating_add(2)
            }
            Some(at) => at.saturating_add(1),
            None => bytes.len(),
        };
        // Every ending is ASCII, so `end` is a character boundary.
        let (line, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(line)
    }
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
