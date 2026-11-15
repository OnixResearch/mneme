//! Checklist items: `* [ ] open`, `* [x] done`.
//!
//! A checklist item is a list item — `*`, `-` or a run of `*`, after optional
//! indentation — whose text starts with a box: `[ ]` is open, `[x]`, `[X]` and
//! `[*]` are done. Toggling rewrites only the box character, so every other
//! byte of the source is kept.
//!
//! Task views recognize one each of `📅 YYYY-MM-DD` (due), `⏳ YYYY-MM-DD`
//! (scheduled), `🛫 YYYY-MM-DD` (start) and `✅ YYYY-MM-DD` (done date), in any
//! order. A marker must be separated by whitespace or a line boundary and be
//! followed by one space and a valid Gregorian date from year 0001 through
//! 9999. Other Obsidian Tasks syntax remains ordinary task text.

/// One checklist item and the dates understood by task views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The zero-based source line.
    #[allow(unknown_lints, usize_in_public_api)] // a zero-based source line
    pub line: usize,
    pub text: String,
    pub is_done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub start: Option<String>,
    pub done: Option<String>,
}

/// The valid `YYYY-MM-DD` value, or `None` for any other text.
pub fn parse_date(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| !matches!(index, 4 | 7) && !byte.is_ascii_digit())
    {
        return None;
    }
    let year = value.get(..4)?.parse::<u16>().ok()?;
    let month = value.get(5..7)?.parse::<u8>().ok()?;
    let day = value.get(8..10)?.parse::<u8>().ok()?;
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => return None,
    };
    (year > 0 && (1..=days).contains(&day)).then(|| value.to_owned())
}

/// Checklist items outside Markdown and AsciiDoc verbatim blocks.
pub fn items(source: &str, format: crate::Format) -> Vec<Item> {
    let mut state = crate::editing::highlight::LineState::start(format);
    let mut found = Vec::with_capacity(source.lines().count());
    for (line, text) in source.lines().enumerate() {
        let (spans, next) = crate::editing::highlight::scan(state, text);
        let is_block_line = spans.iter().any(|span| {
            matches!(
                span.category,
                crate::editing::highlight::Category::Verbatim
                    | crate::editing::highlight::Category::Comment
                    | crate::editing::highlight::Category::Delimiter
            ) || span.category == crate::editing::highlight::Category::Attribute
                && span.start == 0
                && span.end == text.len()
        });
        if !is_block_line && let Some(item) = item(text, line) {
            found.push(item);
        }
        state = next;
    }
    found
}

fn item(line: &str, number: usize) -> Option<Item> {
    let column = marker_column(line)?;
    let body = line.get(column.checked_add(3)?..)?;
    let mut dates = [None, None, None, None];
    let mut ranges = Vec::with_capacity(4);
    for (index, marker) in ["📅", "⏳", "🛫", "✅"].iter().enumerate() {
        if let Some((range, date)) = date_token(body, marker) {
            dates[index] = Some(date);
            ranges.push(range);
        }
    }
    ranges.sort_by_key(|range| range.start);
    let mut text = String::with_capacity(body.len());
    let mut copied = 0;
    for range in ranges {
        if range.start >= copied {
            text.push_str(body.get(copied..range.start)?);
            text.push(' ');
            copied = range.end;
        }
    }
    text.push_str(body.get(copied..)?);
    Some(Item {
        line: number,
        text: text.split_whitespace().collect::<Vec<_>>().join(" "),
        is_done: line.as_bytes()[column] != b' ',
        due: dates[0].take(),
        scheduled: dates[1].take(),
        start: dates[2].take(),
        done: dates[3].take(),
    })
}

fn date_token(line: &str, marker: &str) -> Option<(std::ops::Range<usize>, String)> {
    let start = line.find(marker)?;
    if line
        .get(..start)?
        .chars()
        .next_back()
        .is_some_and(|ch| !ch.is_whitespace())
    {
        return None;
    }
    let marker_end = start.checked_add(marker.len())?;
    let date = line.get(marker_end..)?.strip_prefix(' ')?;
    let value = date.get(..10)?;
    if date
        .get(10..)?
        .chars()
        .next()
        .is_some_and(|ch| !ch.is_whitespace())
    {
        return None;
    }
    Some((start..marker_end.checked_add(11)?, parse_date(value)?))
}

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

    #[test]
    fn dates_require_real_iso_calendar_days() {
        assert_eq!(parse_date("2024-02-29").as_deref(), Some("2024-02-29"));
        assert_eq!(parse_date("2023-02-29"), None);
        assert_eq!(parse_date("2026-04-31"), None);
        assert_eq!(parse_date("2026-4-01"), None);
        assert_eq!(parse_date("0000-01-01"), None);
    }

    #[test]
    fn item_dates_are_parsed_and_verbatim_blocks_are_skipped() {
        let source = "* [ ] Write ✅ 2026-05-05 🛫 2026-05-01 ⏳ 2026-05-02 📅 2026-05-04\n* [ ] Tagged #work\n```md\n* [ ] hidden 📅 2026-05-04\n```\n* [x] Done\n";
        let found = items(source, crate::Format::Markdown);
        assert_eq!(found.len(), 3);
        assert_eq!(
            found[0],
            Item {
                line: 0,
                text: "Write".to_owned(),
                is_done: false,
                due: Some("2026-05-04".to_owned()),
                scheduled: Some("2026-05-02".to_owned()),
                start: Some("2026-05-01".to_owned()),
                done: Some("2026-05-05".to_owned()),
            }
        );
        assert_eq!(found[1].line, 1);
        assert_eq!(found[1].text, "Tagged #work");
        assert_eq!(found[2].line, 5);
        assert!(found[2].is_done);
        assert_eq!(found[2].text, "Done");
    }

    #[test]
    fn asciidoc_blocks_hide_checklist_lines() {
        let source = "* [ ] visible\n----\n* [ ] hidden\n----\n* [x] also visible\n";
        let found = items(source, crate::Format::AsciiDoc);
        assert_eq!(
            found
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>(),
            vec!["visible", "also visible"]
        );
    }
}
