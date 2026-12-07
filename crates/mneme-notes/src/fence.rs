//! Markdown fenced code blocks, delimited as CommonMark §4.5 delimits them.
//!
//! A fence opens with a run of at least three backticks or three tildes. The
//! info string after a backtick run holds no backtick, so a line such as
//! ```` ``` `x` ``` ```` is inline code, not a fence. The block closes at a
//! line whose run is of the same character, at least as long as the opening
//! run, followed only by spaces and tabs; a block that never closes runs to the
//! end of the note. Leading whitespace before either run is skipped, so fences
//! inside list items open and close; a caller that limits indentation checks
//! it itself. Every rule in this crate and the desktop that asks whether a
//! Markdown line is fenced code asks this one.

/// An open Markdown fenced code block: its fence character and the length of
/// its opening run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fence {
    /// `` b'`' `` or `b'~'`.
    pub character: u8,
    /// The length of the opening run, at least three.
    pub length: usize,
}

impl Fence {
    /// The fence `line` opens, when it opens one.
    pub fn open(line: &str) -> Option<Fence> {
        let trimmed = line.trim_start();
        let character = *trimmed
            .as_bytes()
            .first()
            .filter(|byte| matches!(byte, b'`' | b'~'))?;
        let length = run(trimmed, character);
        let is_open = length >= 3 && (character == b'~' || !trimmed[length..].contains('`'));
        is_open.then_some(Fence { character, length })
    }

    /// Whether `line` closes this fence: a run of its character at least as
    /// long as the opening run and nothing after it but spaces, tabs and the
    /// line break.
    pub fn closes(self, line: &str) -> bool {
        let trimmed = line.trim_start();
        let length = run(trimmed, self.character);
        length >= self.length
            && trimmed[length..]
                .bytes()
                .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    }
}

/// The length of the run of `character` that `text` starts with.
fn run(text: &str, character: u8) -> usize {
    text.bytes().take_while(|byte| *byte == character).count()
}

#[cfg(test)]
mod tests {
    use super::Fence;

    #[test]
    fn a_fence_opens_on_three_or_more_of_one_character() {
        assert_eq!(
            Fence::open("```rust"),
            Some(Fence {
                character: b'`',
                length: 3
            })
        );
        assert_eq!(
            Fence::open("  ~~~~ info `with` ticks"),
            Some(Fence {
                character: b'~',
                length: 4
            })
        );
        assert_eq!(Fence::open("``"), None);
        assert_eq!(Fence::open("``` `inline` ```"), None);
        assert_eq!(Fence::open("----"), None);
    }

    #[test]
    fn only_a_run_at_least_as_long_with_a_blank_suffix_closes() {
        let four = Fence {
            character: b'`',
            length: 4,
        };
        assert!(!four.closes("```"));
        assert!(four.closes("````"));
        assert!(four.closes("  `````  \t\n"));
        assert!(!four.closes("````rust"));
        assert!(!four.closes("~~~~"));
        assert!(!four.closes(""));
    }
}
