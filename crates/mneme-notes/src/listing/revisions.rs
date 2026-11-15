//! A bounded line comparison between an older source and the current text.
//!
//! The result retains each line's role in the comparison. It refuses inputs
//! outside its byte or line bound instead of returning a misleading partial diff.

const MAX_SOURCE_BYTES: usize = 1_048_576;
const MAX_LINES: usize = 512;

/// How one line participates in the comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The line occurs in both sources in the same order.
    Unchanged,
    /// The line occurs only in the older source.
    Removed,
    /// The line occurs only in the current text.
    Added,
}

/// One line in a comparison, with an explicit change kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub kind: Kind,
    pub text: String,
}

/// Why a line comparison could not be completed within its bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The combined UTF-8 inputs exceed the byte bound.
    SourceTooLarge,
    /// Either input contains more lines than the comparison bound.
    TooManyLines,
}

impl Error {
    /// A plain explanation suitable for a user-facing error message.
    pub const fn message(self) -> &'static str {
        match self {
            Error::SourceTooLarge => "source exceeds the comparison byte bound",
            Error::TooManyLines => "source exceeds the comparison line bound",
        }
    }
}

/// Compare `older` with `current` using a bounded longest-common-subsequence diff.
///
/// Lines are compared without their newline terminator, with CRLF normalized
/// to LF. A trailing newline is therefore not presented as an extra empty line.
pub fn compare(older: &str, current: &str) -> Result<Vec<LineChange>, Error> {
    let Some(total_bytes) = older.len().checked_add(current.len()) else {
        return Err(Error::SourceTooLarge);
    };
    if total_bytes > MAX_SOURCE_BYTES {
        return Err(Error::SourceTooLarge);
    }
    let older_lines = split_lines(older);
    let current_lines = split_lines(current);
    if older_lines.len() > MAX_LINES || current_lines.len() > MAX_LINES {
        return Err(Error::TooManyLines);
    }
    compare_lines(&older_lines, &current_lines)
}

fn split_lines(source: &str) -> Vec<&str> {
    source
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

fn compare_lines(older: &[&str], current: &[&str]) -> Result<Vec<LineChange>, Error> {
    let columns = current.len().checked_add(1).ok_or(Error::TooManyLines)?;
    let rows = older.len().checked_add(1).ok_or(Error::TooManyLines)?;
    let cells = rows.checked_mul(columns).ok_or(Error::TooManyLines)?;
    let mut scores = vec![0_u16; cells];
    for old_index in (0..older.len()).rev() {
        for current_index in (0..current.len()).rev() {
            let cell = old_index * columns + current_index;
            scores[cell] = if older[old_index] == current[current_index] {
                scores[(old_index + 1) * columns + current_index + 1] + 1
            } else {
                scores[(old_index + 1) * columns + current_index]
                    .max(scores[old_index * columns + current_index + 1])
            };
        }
    }
    collect_changes(older, current, &scores, columns)
}

fn collect_changes(
    older: &[&str],
    current: &[&str],
    scores: &[u16],
    columns: usize,
) -> Result<Vec<LineChange>, Error> {
    let capacity = older
        .len()
        .checked_add(current.len())
        .ok_or(Error::TooManyLines)?;
    let mut changes = Vec::with_capacity(capacity);
    let (mut old_index, mut current_index) = (0, 0);
    while old_index < older.len() || current_index < current.len() {
        if old_index < older.len()
            && current_index < current.len()
            && older[old_index] == current[current_index]
        {
            changes.push(LineChange {
                kind: Kind::Unchanged,
                text: older[old_index].to_owned(),
            });
            old_index += 1;
            current_index += 1;
        } else if old_index < older.len()
            && (current_index == current.len()
                || scores[(old_index + 1) * columns + current_index]
                    >= scores[old_index * columns + current_index + 1])
        {
            changes.push(LineChange {
                kind: Kind::Removed,
                text: older[old_index].to_owned(),
            });
            old_index += 1;
        } else {
            changes.push(LineChange {
                kind: Kind::Added,
                text: current[current_index].to_owned(),
            });
            current_index += 1;
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn marks_unchanged_removed_and_added_lines_in_order() {
        let changes =
            super::compare("first\nkeep\nold\n", "first\nkeep\nnew\n").expect("bounded diff");
        assert_eq!(
            changes,
            vec![
                super::LineChange {
                    kind: super::Kind::Unchanged,
                    text: "first".to_owned()
                },
                super::LineChange {
                    kind: super::Kind::Unchanged,
                    text: "keep".to_owned()
                },
                super::LineChange {
                    kind: super::Kind::Removed,
                    text: "old".to_owned()
                },
                super::LineChange {
                    kind: super::Kind::Added,
                    text: "new".to_owned()
                },
            ]
        );
    }

    #[test]
    fn treats_crlf_as_line_terminators_and_empty_input_as_no_lines() {
        assert_eq!(
            super::compare("first\r\nlast", "first\nlast")
                .expect("bounded diff")
                .len(),
            2
        );
        assert!(super::compare("", "").expect("empty diff").is_empty());
    }

    #[test]
    fn refuses_inputs_over_either_comparison_bound() {
        let too_large = "x".repeat(super::MAX_SOURCE_BYTES + 1);
        assert_eq!(
            super::compare(&too_large, ""),
            Err(super::Error::SourceTooLarge)
        );
        let too_many_lines = "x\n".repeat(super::MAX_LINES + 1);
        assert_eq!(
            super::compare(&too_many_lines, ""),
            Err(super::Error::TooManyLines)
        );
    }
}
