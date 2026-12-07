//! Markdown fenced code blocks, delimited as CommonMark §4.5 delimits them.
//!
//! A fence opens with a run of at least three backticks or three tildes,
//! indented at most three columns past the content of the container it is in.
//! The info string after a backtick run holds no backtick, so a line such as
//! ```` ``` `x` ``` ```` is inline code, not a fence. The block closes at a
//! line whose run is of the same character, at least as long as the opening
//! run, indented at most three columns past the container and followed only by
//! ASCII spaces and tabs; a block that never closes runs to the end of the
//! note.
//!
//! Containers are found before fences are matched: block quote markers (`>`)
//! and list item markers are prefixes of a line, and a line indented to an
//! open list item's content column continues that item, so a fence on a list
//! marker line, in a quote or in a list item opens there. Indentation is ASCII
//! spaces and tabs counted in columns, with a tab advancing to the next
//! multiple of four; any other whitespace is content. Each line is read without
//! exactly its line ending (`\n`, `\r\n` or `\r`). Every rule in this crate and
//! the desktop that asks whether a Markdown line is fenced code asks
//! [`Scanner`].

/// Columns one tab advances to the next multiple of.
const TAB_STOP: usize = 4;
/// The most columns a fence may be indented past its container's content.
const MAX_INDENT: usize = 3;
/// List items a scanner tracks; a deeper item takes the innermost place.
const NESTING_LIMIT: usize = 8;

/// An open Markdown fenced code block: its fence character, the length of its
/// opening run and the container its lines are in.
///
/// Only a [`Scanner`] opens one, so its character is always `` ` `` or `~`
/// and every run length it slices by falls on a character boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fence {
    character: u8,
    length: usize,
    /// Block quote markers in front of every line of the block.
    quotes: usize,
    /// The column the container's content starts at.
    column: usize,
    /// The columns the opening run is indented past `column`.
    indent: usize,
}

impl Fence {
    /// `` b'`' `` or `b'~'`.
    pub fn character(self) -> u8 {
        self.character
    }

    /// The length of the opening run, at least three.
    pub fn length(self) -> usize {
        self.length
    }

    /// The columns the opening run is indented past its container's content;
    /// that much indentation is removed from each code line.
    pub fn indent(self) -> usize {
        self.indent
    }

    /// Whether `line` closes this fence: after the container's quote markers,
    /// a run of its character at least as long as the opening run, indented at
    /// most three columns past the container's content, then nothing but ASCII
    /// spaces and tabs before the line ending.
    pub fn closes(self, line: &str) -> bool {
        let text = without_line_ending(line);
        let (byte, column) = self.inside(text);
        let rest = text.get(byte..).unwrap_or_default();
        let (columns, bytes) = indentation(rest, column);
        let relative = column.saturating_add(columns).saturating_sub(self.column);
        let after = rest.get(bytes..).unwrap_or_default();
        let length = run(after, self.character);
        relative <= MAX_INDENT
            && length >= self.length
            && after
                .get(length..)
                .is_some_and(|suffix| suffix.bytes().all(|byte| matches!(byte, b' ' | b'\t')))
    }

    /// The byte of `line` its code starts at: after the container's quote
    /// markers and its content column, and at most the opening run's
    /// indentation more.
    pub fn code_start(self, line: &str) -> usize {
        let text = without_line_ending(line);
        let (mut byte, mut column) = self.inside(text);
        let target = self.column.saturating_add(self.indent);
        for blank in text.bytes().skip(byte) {
            let next = match blank {
                b' ' | b'\t' => advance(column, blank),
                _ => break,
            };
            if next > target {
                break;
            }
            byte = byte.saturating_add(1);
            column = next;
        }
        byte
    }

    /// The byte and column after up to this fence's quote markers.
    fn inside(self, text: &str) -> (usize, usize) {
        let (_, byte, column) = quote_prefix(text, self.quotes);
        (byte, column)
    }
}

/// What one Markdown line is to fenced code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Outside fenced code.
    Text,
    /// The opening fence of a block; its info string starts at byte `info`.
    Open { fence: Fence, info: usize },
    /// A line of code, its code starting at byte `code`.
    Code { code: usize },
    /// The closing fence.
    Close,
}

impl Line {
    /// Whether the line is fenced code or one of its fences.
    pub fn is_code(self) -> bool {
        !matches!(self, Line::Text)
    }
}

/// The containers and fenced code block the next Markdown line starts in.
///
/// Feed every line of a source in order to [`Scanner::line`]. Front matter is
/// the caller's to skip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Scanner {
    fence: Option<Fence>,
    /// Block quote markers in front of the previous line.
    quotes: usize,
    /// The content columns of the open list items, outermost first; unused
    /// places are zero.
    items: [usize; NESTING_LIMIT],
    depth: usize,
}

impl Scanner {
    /// The fenced code block the next line starts in, when one is open.
    pub fn fence(self) -> Option<Fence> {
        self.fence
    }

    /// What `line` is, and the state after it.
    pub fn line(&mut self, line: &str) -> Line {
        let text = without_line_ending(line);
        if let Some(fence) = self.fence {
            if fence.closes(text) {
                self.fence = None;
                return Line::Close;
            }
            return Line::Code {
                code: fence.code_start(text),
            };
        }
        let (quotes, mut byte, mut column) = quote_prefix(text, usize::MAX);
        if quotes != self.quotes {
            self.quotes = quotes;
            self.close_items(0);
        }
        let quote_column = column;
        let rest = text.get(byte..).unwrap_or_default();
        let (columns, bytes) = indentation(rest, column);
        if bytes == rest.len() {
            return Line::Text;
        }
        self.close_items(column.saturating_add(columns));
        loop {
            let base = self.container().unwrap_or(quote_column);
            let rest = text.get(byte..).unwrap_or_default();
            let (columns, bytes) = indentation(rest, column);
            let start = column.saturating_add(columns);
            let after = rest.get(bytes..).unwrap_or_default();
            let indent = start.saturating_sub(base);
            if indent > MAX_INDENT || is_thematic_break(after) {
                return Line::Text;
            }
            if let Some(marker) = list_marker(after) {
                let marker_byte = byte.saturating_add(bytes).saturating_add(marker);
                let marker_column = start.saturating_add(marker);
                let rest = text.get(marker_byte..).unwrap_or_default();
                let (spaces, space_bytes) = indentation(rest, marker_column);
                let is_empty = space_bytes == rest.len();
                let content = if is_empty || spaces > MAX_INDENT.saturating_add(1) {
                    marker_column.saturating_add(1)
                } else {
                    marker_column.saturating_add(spaces)
                };
                self.open_item(content);
                if is_empty {
                    return Line::Text;
                }
                byte = marker_byte;
                column = marker_column;
                continue;
            }
            let Some((character, length, info)) = opening(after) else {
                return Line::Text;
            };
            let fence = Fence {
                character,
                length,
                quotes,
                column: base,
                indent,
            };
            self.fence = Some(fence);
            return Line::Open {
                fence,
                info: byte.saturating_add(bytes).saturating_add(info),
            };
        }
    }

    /// The content column of the innermost open list item.
    fn container(self) -> Option<usize> {
        self.depth
            .checked_sub(1)
            .and_then(|innermost| self.items.get(innermost).copied())
    }

    /// Close every list item whose content starts right of `column`.
    fn close_items(&mut self, column: usize) {
        while let Some(innermost) = self.depth.checked_sub(1) {
            match self.items.get_mut(innermost) {
                Some(item) if *item > column => *item = 0,
                Some(_) | None => return,
            }
            self.depth = innermost;
        }
    }

    /// Open a list item whose content starts at `column`.
    fn open_item(&mut self, column: usize) {
        let place = self.depth.min(NESTING_LIMIT.saturating_sub(1));
        if let Some(item) = self.items.get_mut(place) {
            *item = column;
            self.depth = place.saturating_add(1);
        }
    }
}

/// The character, run length and info-string byte of the fence `text` opens,
/// `text` starting at its run.
fn opening(text: &str) -> Option<(u8, usize, usize)> {
    let character = *text
        .as_bytes()
        .first()
        .filter(|byte| matches!(byte, b'`' | b'~'))?;
    let length = run(text, character);
    let info = text.get(length..)?;
    let is_open = length >= 3 && (character == b'~' || !info.contains('`'));
    is_open.then_some((character, length, length))
}

/// `line` without exactly its line ending: `\n`, `\r\n` or `\r`.
fn without_line_ending(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// Up to `limit` block quote markers at the start of `text`, each indented at
/// most three columns and followed by an optional space or tab: their count
/// and the byte and column after them.
fn quote_prefix(text: &str, limit: usize) -> (usize, usize, usize) {
    let mut quotes = 0_usize;
    let mut byte = 0_usize;
    let mut column = 0_usize;
    while quotes < limit {
        let rest = text.get(byte..).unwrap_or_default();
        let (columns, bytes) = indentation(rest, column);
        if columns > MAX_INDENT || rest.as_bytes().get(bytes) != Some(&b'>') {
            break;
        }
        quotes = quotes.saturating_add(1);
        byte = byte.saturating_add(bytes).saturating_add(1);
        column = column.saturating_add(columns).saturating_add(1);
        if let Some(blank) = text
            .as_bytes()
            .get(byte)
            .copied()
            .filter(|byte| matches!(byte, b' ' | b'\t'))
        {
            byte = byte.saturating_add(1);
            column = advance(column, blank);
        }
    }
    (quotes, byte, column)
}

/// The columns and bytes of the ASCII spaces and tabs `text` starts with, when
/// it starts at `column`.
fn indentation(text: &str, column: usize) -> (usize, usize) {
    let mut end = column;
    let mut bytes = 0_usize;
    for blank in text.bytes() {
        if !matches!(blank, b' ' | b'\t') {
            break;
        }
        end = advance(end, blank);
        bytes = bytes.saturating_add(1);
    }
    (end.saturating_sub(column), bytes)
}

/// The column after a space or tab at `column`.
fn advance(column: usize, blank: u8) -> usize {
    if blank == b'\t' {
        column
            .saturating_add(TAB_STOP)
            .saturating_sub(column % TAB_STOP)
    } else {
        column.saturating_add(1)
    }
}

/// The byte length of the list item marker `text` starts with: `-`, `+` or
/// `*`, or one to nine digits and `.` or `)`, then a space, a tab or nothing.
fn list_marker(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let length = match bytes.first()? {
        b'-' | b'+' | b'*' => 1,
        _ if (1..=9).contains(&digits) && matches!(bytes.get(digits), Some(b'.' | b')')) => {
            digits.saturating_add(1)
        }
        _ => return None,
    };
    matches!(bytes.get(length), None | Some(b' ' | b'\t')).then_some(length)
}

/// Whether `text` is a thematic break: three or more of one of `-`, `*` and
/// `_`, with only spaces and tabs between and after them.
fn is_thematic_break(text: &str) -> bool {
    let Some(character) = text
        .bytes()
        .next()
        .filter(|byte| matches!(byte, b'-' | b'*' | b'_'))
    else {
        return false;
    };
    let marks = text.bytes().filter(|byte| *byte == character).count();
    marks >= 3
        && text
            .bytes()
            .all(|byte| byte == character || matches!(byte, b' ' | b'\t'))
}

/// The length of the run of `character` that `text` starts with.
fn run(text: &str, character: u8) -> usize {
    text.bytes().take_while(|byte| *byte == character).count()
}

#[cfg(test)]
mod tests {
    use super::{Line, Scanner};

    /// What each line of `source` is.
    fn kinds(source: &str) -> Vec<&'static str> {
        let mut scanner = Scanner::default();
        source
            .split_inclusive('\n')
            .map(|line| match scanner.line(line) {
                Line::Text => "text",
                Line::Open { .. } => "open",
                Line::Code { .. } => "code",
                Line::Close => "close",
            })
            .collect()
    }

    #[test]
    fn a_fence_opens_on_three_or_more_of_one_character() {
        let opened = |line: &str| match Scanner::default().line(line) {
            Line::Open { fence, info } => {
                Some((fence.character(), fence.length(), fence.indent(), info))
            }
            Line::Text | Line::Code { .. } | Line::Close => None,
        };
        assert_eq!(opened("```rust\n"), Some((b'`', 3, 0, 3)));
        assert_eq!(opened("  ~~~~ info `with` ticks"), Some((b'~', 4, 2, 6)));
        for line in [
            "``",
            "``` `inline` ```",
            "----",
            "    ```",
            "\u{a0}```",
            "\u{3000}```",
        ] {
            assert_eq!(kinds(line), vec!["text"], "{line:?}");
        }
    }

    #[test]
    fn only_a_run_at_least_as_long_with_an_ascii_blank_suffix_closes() {
        for (closer, closes) in [
            ("```", false),
            ("````", true),
            ("  `````  \t", true),
            ("   ````", true),
            ("    ````", false),
            ("\t````", false),
            ("````rust", false),
            ("~~~~", false),
            ("````\u{a0}", false),
            ("\u{a0}````", false),
            ("````\u{2003}", false),
        ] {
            for ending in ["", "\n", "\r\n", "\r"] {
                let source = format!("````\n{closer}{ending}");
                let expected = if closes { "close" } else { "code" };
                assert_eq!(kinds(&source), vec!["open", expected], "{source:?}");
            }
        }
        assert_eq!(kinds("````\n\n"), vec!["open", "code"]);
    }

    #[test]
    fn indentation_counts_columns_with_four_column_tab_stops() {
        assert_eq!(kinds("   ```"), vec!["open"]);
        assert_eq!(kinds(" \t```"), vec!["text"]);
        assert_eq!(kinds("\t```"), vec!["text"]);
    }

    #[test]
    fn a_fence_in_a_list_item_or_quote_opens_past_its_container() {
        assert_eq!(
            kinds("- ```\n  code\n  ```\n"),
            vec!["open", "code", "close"]
        );
        assert_eq!(
            kinds("1. item\n   ```\n   code\n   ```\nafter\n"),
            vec!["text", "open", "code", "close", "text"]
        );
        assert_eq!(
            kinds("- a\n  - b\n\n      ```\n      code\n      ```\n"),
            vec!["text", "text", "text", "open", "code", "close"]
        );
        assert_eq!(
            kinds("- a\n  - b\n\n        ```\n"),
            vec!["text", "text", "text", "text"]
        );
        assert_eq!(
            kinds("- a\n\n  ```\n  code\n  ```\n"),
            vec!["text", "text", "open", "code", "close"]
        );
        assert_eq!(
            kinds("> ```\n> code\n> ```\n"),
            vec!["open", "code", "close"]
        );
        assert_eq!(
            kinds("> - ```\n>   code\n>   ```\n"),
            vec!["open", "code", "close"]
        );
    }

    #[test]
    fn indentation_past_a_container_is_not_a_fence() {
        assert_eq!(kinds("- a\n\n      ```\n"), vec!["text", "text", "text"]);
        assert_eq!(kinds("text\n\n    ```\n"), vec!["text", "text", "text"]);
        assert_eq!(kinds("- a\n\nafter\n    ```\n"), vec!["text"; 4]);
        assert_eq!(kinds("* * *\n    ```\n"), vec!["text", "text"]);
    }

    #[test]
    fn code_lines_drop_the_container_and_up_to_the_opening_indent() {
        let mut scanner = Scanner::default();
        let source = ["> - ```", ">       deep", ">   flush", ">  short", "> \tx"];
        let starts: Vec<usize> = source
            .iter()
            .map(|line| match scanner.line(line) {
                Line::Code { code } => code,
                Line::Text | Line::Open { .. } | Line::Close => usize::MAX,
            })
            .collect();
        assert_eq!(starts, vec![usize::MAX, 4, 4, 3, 3]);
        let mut scanner = Scanner::default();
        assert!(scanner.line("  ```").is_code());
        assert_eq!(scanner.line("     code"), Line::Code { code: 2 });
        assert_eq!(scanner.line(" code"), Line::Code { code: 1 });
    }
}
