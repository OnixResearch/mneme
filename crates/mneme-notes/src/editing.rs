//! The pure logic behind editing a note's source.
//!
//! Positions are [`Caret`]s: a zero-based line and a byte offset within that
//! line, the coordinates the desktop's text editor reports. Lines are split on
//! `\n`, and a trailing `\r` belongs to the line ending, not to its text.

pub mod autosave;
pub mod completion;
pub mod find;
pub mod highlight;
pub mod outline;
pub mod tasks;
pub mod undo;

/// A position in a source: a zero-based line and a byte offset in that line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Caret {
    pub line: usize,
    /// Byte offset within the line, on a character boundary.
    pub column: usize,
}

/// The text of every line of `source`, without line endings.
pub fn lines(source: &str) -> impl Iterator<Item = &str> {
    source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}
