//! Checklist items: `* [ ] open`, `* [x] done`.
//!
//! A checklist item is a list item — `*`, `-` or a run of `*`, after optional
//! indentation — whose text starts with a box: `[ ]` is open, `[x]`, `[X]` and
//! `[*]` are done. Toggling rewrites only the box character, so every other
//! byte of the source is kept.

/// The box state of `line` when it is a checklist item.
pub fn state(line: &str) -> Option<bool> {
    marker_column(line).map(|column| line.as_bytes()[column] != b' ')
}

/// `source` with the checklist item on `line` toggled, or `None` when that line
/// is not a checklist item.
#[allow(unknown_lints, usize_in_public_api)] // a zero-based line number
pub fn toggle(source: &str, line: usize) -> Option<String> {
    let start = line_start(source, line)?;
    let text = super::lines(&source[start..]).next()?;
    let column = marker_column(text)?;
    let position = start + column;
    let replacement = if text.as_bytes()[column] == b' ' {
        "x"
    } else {
        " "
    };
    let mut toggled = String::with_capacity(source.len());
    toggled.push_str(&source[..position]);
    toggled.push_str(replacement);
    toggled.push_str(&source[position + 1..]);
    Some(toggled)
}

/// The byte offset of the character inside the box of a checklist item.
fn marker_column(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line.as_bytes()[indent..];
    let marker = match rest.first()? {
        b'*' => rest.iter().take_while(|byte| **byte == b'*').count(),
        b'-' => 1,
        _ => return None,
    };
    let after = &rest[marker..];
    let is_task = after.len() >= 5
        && after[0] == b' '
        && after[1] == b'['
        && matches!(after[2], b' ' | b'x' | b'X' | b'*')
        && after[3] == b']'
        && after[4] == b' ';
    is_task.then_some(indent + marker + 2)
}

/// The byte offset where `line` starts in `source`.
fn line_start(source: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return Some(0);
    }
    source
        .match_indices('\n')
        .nth(line - 1)
        .map(|(offset, _)| offset + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checklist_items_report_their_state() {
        assert_eq!(state("* [ ] open"), Some(false));
        assert_eq!(state("  ** [x] done"), Some(true));
        assert_eq!(state("- [*] done"), Some(true));
        assert_eq!(state("* [X] done"), Some(true));
        assert_eq!(state("* plain item"), None);
        assert_eq!(state("[ ] not a list"), None);
        assert_eq!(state("* [ ]"), None);
        assert_eq!(state(". [ ] ordered"), None);
    }

    #[test]
    fn toggling_rewrites_only_the_box_character() {
        let source = "= Plan\r\n\r\n* [ ] write\r\n* [x] test\r\n";
        let done = toggle(source, 2).expect("toggle");
        assert_eq!(done, "= Plan\r\n\r\n* [x] write\r\n* [x] test\r\n");
        let reopened = toggle(&done, 3).expect("toggle");
        assert_eq!(reopened, "= Plan\r\n\r\n* [x] write\r\n* [ ] test\r\n");
        assert_eq!(toggle(source, 0), None);
        assert_eq!(toggle(source, 9), None);
        assert_eq!(
            toggle("é\n* [ ] ünïcode", 1).as_deref(),
            Some("é\n* [x] ünïcode")
        );
    }
}
