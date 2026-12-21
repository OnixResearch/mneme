//! Markdown list items edited as an outline.
//!
//! An item is its marker line with every following line indented deeper than
//! its marker, blank lines between them included; trailing blank lines are
//! not part of it. [`shift`] indents, outdents or moves the item holding the
//! caret together with its children as one change to the source and keeps
//! every other byte. Lines in fenced code or front matter are never items.

/// Columns a tab counts as in an indent.
const TAB_COLUMNS: usize = 4;
/// Ancestors one trail lists at most.
const TRAIL_LIMIT: usize = 64;

/// One Markdown list item and its children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The zero-based line of the item's marker.
    pub line: usize,
    /// The columns before the marker.
    pub indent: usize,
    /// The columns from the start of the line to the item's text: the indent
    /// a child of the item takes.
    pub content: usize,
    /// The item's zero-based lines with its children.
    pub lines: std::ops::Range<usize>,
}

/// One outliner command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    /// Make the item the last child of the sibling before it.
    Indent,
    /// Make the item a sibling of its parent, in place: siblings after it
    /// become its children.
    Outdent,
    /// Swap the item with the sibling before it.
    Up,
    /// Swap the item with the sibling after it.
    Down,
}

/// A source after one outliner command, and where the caret moved with the
/// item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shifted {
    pub source: String,
    pub line: usize,
    pub column: usize,
}

/// The innermost list item holding zero-based `line`, when it is in one.
#[allow(unknown_lints, usize_in_public_api)] // line indexes mirror the editor's line positions
pub fn item_at(source: &str, line: usize) -> Option<Item> {
    let lines: Vec<&str> = source.split('\n').collect();
    let code = code_lines(&lines);
    innermost(&lines, &code, line)
}

/// The marker lines of the items enclosing the item at zero-based `line`,
/// outermost first: the trail a zoomed view shows above the item.
#[allow(unknown_lints, usize_in_public_api)] // line indexes mirror the editor's line positions
pub fn ancestors(source: &str, line: usize) -> Vec<usize> {
    let lines: Vec<&str> = source.split('\n').collect();
    let code = code_lines(&lines);
    let mut found = Vec::with_capacity(TRAIL_LIMIT);
    let mut current = innermost(&lines, &code, line);
    // Each parent is indented less than its child, so this ends.
    while let Some(above) = current.and_then(|item| parent(&lines, &code, &item)) {
        if found.len() >= TRAIL_LIMIT {
            break;
        }
        found.push(above.line);
        current = Some(above);
    }
    found.reverse();
    found
}

/// Apply one outliner command to the item holding the caret at zero-based
/// `line` and `column`; `None` when the caret is in no item or the item cannot
/// move that way (no sibling before it to indent under, no parent to outdent
/// from, or no sibling to swap with).
#[allow(unknown_lints, usize_in_public_api)] // line and column indexes mirror the editor's caret
pub fn shift(source: &str, line: usize, column: usize, change: Shift) -> Option<Shifted> {
    let lines: Vec<&str> = source.split('\n').collect();
    let code = code_lines(&lines);
    let item = innermost(&lines, &code, line)?;
    let caret = (line, column);
    match change {
        Shift::Indent => {
            let before = previous_sibling(&lines, &code, &item)?;
            let by = before
                .content
                .checked_sub(item.indent)
                .filter(|by| *by > 0)?;
            Some(deepened(&lines, &item, caret, by))
        }
        Shift::Outdent => {
            let above = parent(&lines, &code, &item)?;
            let by = item.indent.checked_sub(above.indent).filter(|by| *by > 0)?;
            Some(raised(&lines, &item, caret, by))
        }
        Shift::Up => {
            let before = previous_sibling(&lines, &code, &item)?;
            Some(swapped(&lines, &before, &item, caret, true))
        }
        Shift::Down => {
            let after = next_sibling(&lines, &code, &item)?;
            Some(swapped(&lines, &item, &after, caret, false))
        }
    }
}

/// The text of a list item line without its indent, marker, checklist box and
/// trailing `^id` block marker; `None` for a line that is not an item.
pub fn item_text(line: &str) -> Option<String> {
    marker(line)?;
    let trimmed = line.trim_start();
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    // A bullet and its space, or the digits, the `.` or `)` and the space.
    let rest = trimmed.get(
        if digits == 0 {
            2
        } else {
            digits.saturating_add(2)
        }..,
    )?;
    let rest = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .find_map(|checkbox| rest.strip_prefix(checkbox))
        .unwrap_or(rest);
    Some(
        crate::linking::blocks::without_marker(rest)
            .trim()
            .to_owned(),
    )
}

/// Whether the item at zero-based `line` carries Logseq's `collapsed:: true`
/// among the property lines before its first child.
#[allow(unknown_lints, usize_in_public_api)] // line indexes mirror the editor's line positions
pub fn is_marked_collapsed(source: &str, line: usize) -> bool {
    let lines: Vec<&str> = source.split('\n').collect();
    let code = code_lines(&lines);
    let Some(item) = innermost(&lines, &code, line).filter(|item| item.line == line) else {
        return false;
    };
    lines
        .iter()
        .take(item.lines.end)
        .skip(item.line.saturating_add(1))
        .take_while(|text| marker(text).is_none())
        .any(|text| text.trim() == "collapsed:: true")
}

/// The innermost item of `lines` holding `line`.
pub(crate) fn innermost(lines: &[&str], code: &[bool], line: usize) -> Option<Item> {
    let last = line.min(lines.len().checked_sub(1)?);
    for candidate in (0..=last).rev() {
        let text = lines.get(candidate).copied().unwrap_or_default();
        let is_code = code.get(candidate).copied().unwrap_or(false);
        let Some((indent, content)) = marker(text).filter(|_| !is_code) else {
            // A line of text at the margin above ends any list holding `line`.
            if candidate < line && !is_code && !super::is_blank(text) && columns(text) == 0 {
                return None;
            }
            continue;
        };
        let item = Item {
            line: candidate,
            indent,
            content,
            lines: candidate..subtree_end(lines, candidate, indent),
        };
        if item.lines.contains(&line) {
            return Some(item);
        }
        if indent == 0 {
            return None;
        }
    }
    None
}

/// What a line of a Markdown source is to list structure and to the readers
/// of its prose.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Text: an item when it has a marker, and prose either way.
    Prose,
    /// A list item's marker line that opens a fence: an item, whose text
    /// after the marker is the fence's info string rather than prose.
    FenceItem,
    /// Fenced code, a fence or front matter.
    Code,
}

/// What each of `lines` is. Front matter is found as
/// [`crate::frontmatter`] finds it, and the body's fenced code state starts
/// fresh after it.
fn kinds(lines: &[&str]) -> Vec<Kind> {
    let header = crate::frontmatter::line_count(lines).unwrap_or(0);
    let mut scanner = crate::fence::Scanner::default();
    lines
        .iter()
        .enumerate()
        .map(|(index, text)| {
            if index < header {
                return Kind::Code;
            }
            let (next, kind) = std::mem::take(&mut scanner).line(text);
            scanner = next;
            match kind {
                crate::fence::Line::Open { .. } if super::is_markdown_list_item(text) => {
                    Kind::FenceItem
                }
                crate::fence::Line::Open { .. }
                | crate::fence::Line::Code { .. }
                | crate::fence::Line::Close => Kind::Code,
                crate::fence::Line::Text => Kind::Prose,
            }
        })
        .collect()
}

fn lines_of_kind(lines: &[&str], target: Kind) -> Vec<bool> {
    kinds(lines)
        .into_iter()
        .map(|kind| kind == target)
        .collect()
}

/// Which lines are fenced code or front matter, where nothing is an item. A
/// list item whose marker line opens a fence is still an item.
pub(crate) fn code_lines(lines: &[&str]) -> Vec<bool> {
    lines_of_kind(lines, Kind::Code)
}

/// Which lines are prose that block ids and references are read from: not
/// fenced code, front matter or a fence, even one on a list item's marker
/// line.
pub(crate) fn prose_lines(lines: &[&str]) -> Vec<bool> {
    lines_of_kind(lines, Kind::Prose)
}

/// A Markdown list marker line's indent and the column its text starts at.
fn marker(text: &str) -> Option<(usize, usize)> {
    if !super::is_markdown_list_item(text) {
        return None;
    }
    let indent = columns(text);
    let digits = text
        .trim_start()
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    let width = if digits == 0 {
        2
    } else {
        digits.saturating_add(2)
    };
    Some((indent, indent.saturating_add(width)))
}

/// The columns of a line's leading spaces and tabs.
fn columns(text: &str) -> usize {
    text.chars()
        .take_while(|character| matches!(character, ' ' | '\t'))
        .map(|character| if character == '\t' { TAB_COLUMNS } else { 1 })
        .sum()
}

/// One past the last non-blank line after `start` indented deeper than
/// `indent`, before the first line that is not.
fn subtree_end(lines: &[&str], start: usize, indent: usize) -> usize {
    let mut end = start.saturating_add(1);
    for (index, text) in lines.iter().enumerate().skip(start.saturating_add(1)) {
        if super::is_blank(text) {
            continue;
        }
        if columns(text) <= indent {
            break;
        }
        end = index.saturating_add(1);
    }
    end
}

/// The item at `line`, when that line is an item's marker line.
fn item_on(lines: &[&str], line: usize) -> Option<Item> {
    let (indent, content) = marker(lines.get(line)?)?;
    Some(Item {
        line,
        indent,
        content,
        lines: line..subtree_end(lines, line, indent),
    })
}

/// The sibling just before `item`, with nothing shallower between them.
fn previous_sibling(lines: &[&str], code: &[bool], item: &Item) -> Option<Item> {
    for index in (0..item.line).rev() {
        let text = lines.get(index).copied().unwrap_or_default();
        if super::is_blank(text) || code.get(index).copied().unwrap_or(false) {
            continue;
        }
        let depth = columns(text);
        if depth < item.indent {
            return None;
        }
        if depth == item.indent {
            return item_on(lines, index);
        }
    }
    None
}

/// The sibling just after `item`.
fn next_sibling(lines: &[&str], code: &[bool], item: &Item) -> Option<Item> {
    let (index, _) = lines
        .iter()
        .enumerate()
        .skip(item.lines.end)
        .find(|(_, text)| !super::is_blank(text))?;
    if code.get(index).copied().unwrap_or(false) {
        return None;
    }
    item_on(lines, index).filter(|next| next.indent == item.indent)
}

/// The item `item` is a child of.
fn parent(lines: &[&str], code: &[bool], item: &Item) -> Option<Item> {
    if item.indent == 0 {
        return None;
    }
    for index in (0..item.line).rev() {
        let text = lines.get(index).copied().unwrap_or_default();
        if super::is_blank(text) || code.get(index).copied().unwrap_or(false) {
            continue;
        }
        let depth = columns(text);
        if depth >= item.indent {
            continue;
        }
        if let Some(found) = item_on(lines, index) {
            return Some(found);
        }
        // Continuation text of an item above; text at the margin ends the list.
        if depth == 0 {
            return None;
        }
    }
    None
}

/// `lines` with every non-blank line of `item` indented `by` more columns.
fn deepened(lines: &[&str], item: &Item, caret: (usize, usize), by: usize) -> Shifted {
    let padding = " ".repeat(by);
    let mut column = caret.1;
    let rebuilt: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(index, text)| {
            if !item.lines.contains(&index) || super::is_blank(text) {
                return (*text).to_owned();
            }
            if index == caret.0 {
                column = column.saturating_add(by);
            }
            format!("{padding}{text}")
        })
        .collect();
    Shifted {
        source: rebuilt.join("\n"),
        line: caret.0,
        column,
    }
}

/// `lines` with every non-blank line of `item` indented `by` fewer columns.
fn raised(lines: &[&str], item: &Item, caret: (usize, usize), by: usize) -> Shifted {
    let mut column = caret.1;
    let rebuilt: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(index, text)| {
            if !item.lines.contains(&index) || super::is_blank(text) {
                return (*text).to_owned();
            }
            let removed = leading_bytes(text, by);
            if index == caret.0 {
                column = column.saturating_sub(removed);
            }
            text.get(removed..).unwrap_or(text).to_owned()
        })
        .collect();
    Shifted {
        source: rebuilt.join("\n"),
        line: caret.0,
        column,
    }
}

/// The bytes of leading spaces and tabs covering `by` columns of `text`.
fn leading_bytes(text: &str, by: usize) -> usize {
    let mut covered = 0_usize;
    let mut bytes = 0_usize;
    for character in text.chars() {
        if covered >= by || !matches!(character, ' ' | '\t') {
            break;
        }
        covered = covered.saturating_add(if character == '\t' { TAB_COLUMNS } else { 1 });
        bytes = bytes.saturating_add(1);
    }
    bytes
}

/// `lines` with `upper` and `lower`, two adjacent siblings, swapped; the
/// blank lines between them stay between them. The caret moves with the item
/// it is in: `lower` when `is_lower_moved`, `upper` otherwise.
fn swapped(
    lines: &[&str],
    upper: &Item,
    lower: &Item,
    caret: (usize, usize),
    is_lower_moved: bool,
) -> Shifted {
    let order = (0..upper.lines.start)
        .chain(lower.lines.clone())
        .chain(upper.lines.end..lower.lines.start)
        .chain(upper.lines.clone())
        .chain(lower.lines.end..lines.len());
    let source = order
        .filter_map(|index| lines.get(index).copied())
        .collect::<Vec<_>>()
        .join("\n");
    let line = if is_lower_moved {
        upper
            .lines
            .start
            .saturating_add(caret.0.saturating_sub(lower.lines.start))
    } else {
        // The lower item and the gap now come first.
        let before = lower
            .lines
            .end
            .saturating_sub(upper.lines.end)
            .saturating_add(upper.lines.start);
        before.saturating_add(caret.0.saturating_sub(upper.lines.start))
    };
    Shifted {
        source,
        line,
        column: caret.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTLINE: &str =
        "# Plan\n\n- Beds\n  - Tomatoes\n    - Stake them\n  - Beans\n- Paths\n- Shed\n";

    fn moved(source: &str, line: usize, change: Shift) -> Option<(String, usize, usize)> {
        shift(source, line, 4, change).map(|done| (done.source, done.line, done.column))
    }

    #[test]
    fn an_item_holds_its_children_and_not_its_siblings() {
        let item = item_at(OUTLINE, 3).expect("tomatoes");
        assert_eq!((item.line, item.indent, item.content), (3, 2, 4));
        assert_eq!(item.lines, 3..5);
        assert_eq!(item_at(OUTLINE, 4).map(|item| item.line), Some(4));
        assert_eq!(item_at(OUTLINE, 2).map(|item| item.lines), Some(2..6));
        assert_eq!(item_at(OUTLINE, 0), None, "a heading is no item");
        assert_eq!(ancestors(OUTLINE, 4), vec![2, 3]);
        assert!(ancestors(OUTLINE, 6).is_empty());
    }

    #[test]
    fn indenting_takes_the_children_along_and_needs_a_sibling_before() {
        let (source, line, column) = moved(OUTLINE, 5, Shift::Indent).expect("beans");
        assert_eq!(
            source,
            "# Plan\n\n- Beds\n  - Tomatoes\n    - Stake them\n    - Beans\n- Paths\n- Shed\n"
        );
        assert_eq!((line, column), (5, 6));
        assert_eq!(
            moved(OUTLINE, 3, Shift::Indent),
            None,
            "the first child has no sibling to go under"
        );
        let (source, _, _) = moved(OUTLINE, 6, Shift::Indent).expect("paths");
        assert_eq!(
            source,
            "# Plan\n\n- Beds\n  - Tomatoes\n    - Stake them\n  - Beans\n  - Paths\n- Shed\n"
        );
    }

    #[test]
    fn outdenting_and_moving_keep_every_other_byte() {
        let (source, line, column) = moved(OUTLINE, 3, Shift::Outdent).expect("tomatoes");
        assert_eq!(
            source,
            "# Plan\n\n- Beds\n- Tomatoes\n  - Stake them\n  - Beans\n- Paths\n- Shed\n"
        );
        assert_eq!((line, column), (3, 2));
        assert_eq!(
            moved(OUTLINE, 2, Shift::Outdent),
            None,
            "already at the margin"
        );
        let (source, line, _) = moved(OUTLINE, 5, Shift::Up).expect("beans up");
        assert_eq!(
            source,
            "# Plan\n\n- Beds\n  - Beans\n  - Tomatoes\n    - Stake them\n- Paths\n- Shed\n"
        );
        assert_eq!(line, 3);
        let (source, line, _) = moved(OUTLINE, 2, Shift::Down).expect("beds down");
        assert_eq!(
            source,
            "# Plan\n\n- Paths\n- Beds\n  - Tomatoes\n    - Stake them\n  - Beans\n- Shed\n"
        );
        assert_eq!(line, 3);
        assert_eq!(moved(OUTLINE, 7, Shift::Down), None, "the last item");
        assert_eq!(moved(OUTLINE, 3, Shift::Up), None, "the first child");
    }

    #[test]
    fn blank_lines_between_items_stay_and_code_is_never_an_item() {
        let loose = "- One\n\n- Two\n  more two\n\n- Three\n";
        let (source, line, _) = moved(loose, 5, Shift::Up).expect("three up");
        assert_eq!(source, "- One\n\n- Three\n\n- Two\n  more two\n");
        assert_eq!(line, 2);
        let fenced = "```\n- not an item\n```\n- Item\n";
        assert_eq!(item_at(fenced, 1), None);
        assert_eq!(item_at(fenced, 3).map(|item| item.lines), Some(3..4));
        let front = "---\n- tags\n---\n- Real\n";
        assert_eq!(item_at(front, 1), None);
    }

    #[test]
    fn numbered_items_indent_under_their_text_and_text_is_read_bare() {
        let numbered = "1. First\n2. Second\n";
        let (source, _, _) = moved(numbered, 1, Shift::Indent).expect("second");
        assert_eq!(source, "1. First\n   2. Second\n");
        assert_eq!(
            item_text("  - [x] Water the beds ^water-1"),
            Some("Water the beds".to_owned())
        );
        assert_eq!(item_text("12. Twelve"), Some("Twelve".to_owned()));
        assert_eq!(item_text("Plain text"), None);
        let logseq = "- Parent\n  collapsed:: true\n  - Child\n";
        assert!(is_marked_collapsed(logseq, 0));
        assert!(!is_marked_collapsed(logseq, 2));
    }
}
