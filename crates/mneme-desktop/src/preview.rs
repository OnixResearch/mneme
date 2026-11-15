//! A bounded, safe AsciiDoc-subset and Markdown reading view.
//!
//! This is presentation state for the desktop shell, not a canonical document
//! parser. It recognizes the subset documented in the notes shell and skips
//! unsupported constructs without emitting raw markup or executing anything.
//! [`parse_in`] reads a note in its own format; Markdown is read by the
//! `markdown` submodule into the same blocks.
#![forbid(unsafe_code)]

pub mod export;
mod markdown;
pub mod pointer;
pub mod queries;
pub mod transclusion;

/// Sources above this bound are not previewed; the editor still shows them.
pub const PREVIEW_SOURCE_LIMIT: usize = 512 * 1024;

/// Longest inline `link:` label the preview carries.
///
/// The bound keeps one macro's scan proportional to its own text instead of
/// the rest of the paragraph.
pub const LINK_LABEL_LIMIT: usize = 4096;

/// Cells one table keeps; later cells are dropped and the table says so.
pub const TABLE_CELL_LIMIT: usize = 4096;

/// Columns one table lays out.
pub const TABLE_COLUMN_LIMIT: usize = 32;

/// The result of one bounded reading-view parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseOutcome {
    /// Rendered blocks.
    pub blocks: Vec<Block>,
    /// Scanner steps taken by the parse. The count is proportional to the
    /// input length for every input; tests bound it to prove the parse cannot
    /// degrade into a quadratic scan on untrusted document content.
    pub steps: usize,
}

/// One rendered reading block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(Vec<Span>),
    List {
        kind: ListKind,
        items: Vec<ListItem>,
    },
    Code {
        language: Option<String>,
        lines: Vec<String>,
    },
    Quote(Vec<Vec<Span>>),
    Admonition {
        kind: AdmonitionKind,
        spans: Vec<Span>,
    },
    /// An explicit pinned image reference. Invalid targets remain visible as
    /// unavailable blocks, but are never resolved as paths or URLs.
    Image {
        target: String,
        pin: Option<mneme_doc::SourcePin>,
        caption: String,
    },
    Rule,
    /// A Markdown line that is exactly `![[Note]]` or `![[Note#Heading]]`:
    /// the shell shows that note, or that heading's section, in place.
    Embed {
        target: String,
    },
    /// A Markdown `mneme-view` fenced block: a table or board view over the
    /// vault, by its definition.
    View {
        definition: String,
    },
    /// A `|===` table: an optional header row and body rows of inline cells.
    Table {
        header: Option<Vec<Vec<Span>>>,
        rows: Vec<Vec<Vec<Span>>>,
        /// Set when cells beyond [`TABLE_CELL_LIMIT`] were dropped.
        is_truncated: bool,
    },
}

impl Block {
    /// Whether the block's text holds a wiki link to `target`.
    pub fn links_to(&self, target: &str) -> bool {
        self.has_span(|span| matches!(span, Span::Link { target: linked, wiki: true, .. } if linked == target))
    }

    /// Whether the block's text holds any wiki link.
    pub fn has_wiki_link(&self) -> bool {
        self.has_span(|span| matches!(span, Span::Link { wiki: true, .. }))
    }

    /// Whether any inline span of the block's text is one `is_link` accepts.
    fn has_span(&self, is_link: impl Fn(&Span) -> bool) -> bool {
        let is_link = &is_link;
        match self {
            Block::Paragraph(spans) | Block::Admonition { spans, .. } => spans.iter().any(is_link),
            Block::List { items, .. } => items.iter().any(|item| item.spans.iter().any(is_link)),
            Block::Quote(lines) => lines.iter().flatten().any(is_link),
            Block::Table { header, rows, .. } => {
                header.iter().chain(rows).flatten().flatten().any(is_link)
            }
            Block::Heading { .. }
            | Block::Code { .. }
            | Block::Image { .. }
            | Block::Rule
            | Block::Embed { .. }
            | Block::View { .. } => false,
        }
    }
}

/// A list family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullets,
    Ordered,
}

/// One list item with its nesting depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub depth: usize,
    pub spans: Vec<Span>,
    /// The checklist box, when the item is a checklist item.
    pub task: Option<Task>,
}

/// A checklist box and the source line that toggles it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    pub is_done: bool,
    /// The zero-based source line of the item.
    pub line: usize,
}

/// A recognized admonition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmonitionKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AdmonitionKind {
    /// Stable label used by the view and tests.
    pub fn label(self) -> &'static str {
        match self {
            AdmonitionKind::Note => "NOTE",
            AdmonitionKind::Tip => "TIP",
            AdmonitionKind::Important => "IMPORTANT",
            AdmonitionKind::Warning => "WARNING",
            AdmonitionKind::Caution => "CAUTION",
        }
    }
}

/// One inline run inside a paragraph, list item, or admonition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Strong(String),
    Emphasis(String),
    Code(String),
    Link {
        label: String,
        target: String,
        wiki: bool,
    },
    LineBreak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    None,
    Quote,
    Source(Option<String>),
    Admonition(AdmonitionKind),
    TableHeader,
}

/// Parse the documented subset into blocks. Unsupported lines are skipped.
pub fn parse(source: &str) -> Vec<Block> {
    parse_reporting(source).blocks
}

/// Parse a note's source in its format into blocks.
pub fn parse_in(format: mneme_notes::Format, source: &str) -> Vec<Block> {
    parse_reporting_in(format, source).blocks
}

/// A note's blocks, parsed part by part, and which blocks each part renders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    /// Every part's blocks in source order. Checklist lines count from the
    /// note's first line.
    pub blocks: Vec<Block>,
    pub parts: Vec<Part>,
}

/// One part of a note's rendered view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The part's zero-based source lines.
    pub lines: std::ops::Range<usize>,
    /// The part's blocks within [`Rendered::blocks`]; empty when nothing in
    /// the part renders, such as front matter or a comment.
    pub blocks: std::ops::Range<usize>,
}

/// Parse a note in its format part by part, as its rendered view edits it
/// (see [`mneme_notes::editing::outline::parts`]).
pub fn parse_parts(format: mneme_notes::Format, source: &str) -> Rendered {
    let lines: Vec<&str> = source.lines().collect();
    let ranges = mneme_notes::editing::outline::parts(source, format);
    let mut rendered = Rendered {
        blocks: Vec::with_capacity(ranges.len()),
        parts: Vec::with_capacity(ranges.len()),
    };
    for range in ranges {
        let joined = lines
            .get(range.clone())
            .map(|part| part.join("\n"))
            .unwrap_or_default();
        // Only a note's first line opens front matter or a document title: a
        // later part is read after a blank line, which renders nothing, so its
        // own first line is not taken for one.
        let (text, first_line) = match range.start.checked_sub(1) {
            Some(before) => (format!("\n{joined}"), before),
            None => (joined, 0),
        };
        let first = rendered.blocks.len();
        rendered.blocks.extend(
            parse_in(format, &text)
                .into_iter()
                .map(|block| shifted(block, first_line)),
        );
        rendered.parts.push(Part {
            lines: range,
            blocks: first..rendered.blocks.len(),
        });
    }
    rendered
}

/// A block parsed from a part, with its checklist lines counted from the
/// note's first line instead of the part's.
fn shifted(block: Block, by: usize) -> Block {
    let Block::List { kind, items } = block else {
        return block;
    };
    let items = items
        .into_iter()
        .map(|item| ListItem {
            task: item.task.map(|task| Task {
                is_done: task.is_done,
                line: task.line.saturating_add(by),
            }),
            depth: item.depth,
            spans: item.spans,
        })
        .collect();
    Block::List { kind, items }
}

/// Parse a note's source in its format and report the scanner work it took.
pub fn parse_reporting_in(format: mneme_notes::Format, source: &str) -> ParseOutcome {
    match format {
        mneme_notes::Format::AsciiDoc => parse_reporting(source),
        mneme_notes::Format::Markdown => markdown::parse(source),
    }
}

/// Parse the documented subset and report the scanner work it took.
///
/// The step count grows linearly with the source length: every scanner loop
/// counts the characters it examines, so an unclosed markup run cannot hide a
/// quadratic scan behind a fast small input.
pub fn parse_reporting(source: &str) -> ParseOutcome {
    let mut parser = Parser::new();
    let mut steps = 0;
    let line_count = source.lines().count();
    parser.blocks.reserve(line_count);
    parser.paragraph.reserve(line_count);
    for (index, line) in source.lines().enumerate() {
        parser.line = index;
        parser.parse_line(line, &mut steps);
    }
    let blocks = parser.finish(&mut steps);
    ParseOutcome { blocks, steps }
}

/// An open `|===` table.
#[derive(Default)]
struct TableRows {
    /// Cell texts in source order.
    cells: Vec<String>,
    /// The cell count of the first row line, which sets the column count.
    columns: Option<usize>,
    content_lines: usize,
    /// The first row line is followed by a blank line: an implicit header.
    has_implicit_header: bool,
    /// A `[%header]` or `options="header"` attribute preceded the table.
    has_explicit_header: bool,
    is_truncated: bool,
}

impl TableRows {
    fn push_line(&mut self, trimmed: &str, steps: &mut usize) {
        *steps = steps.saturating_add(trimmed.len());
        if trimmed.is_empty() {
            if self.content_lines == 1 && self.cells.len() == self.columns.unwrap_or(0) {
                self.has_implicit_header = true;
            }
            return;
        }
        self.content_lines = self.content_lines.saturating_add(1);
        let Some(row) = trimmed.strip_prefix('|') else {
            // A line without a leading `|` continues the previous cell.
            if let Some(last) = self.cells.last_mut() {
                last.push(' ');
                last.push_str(trimmed);
            }
            return;
        };
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        if self.columns.is_none() {
            self.columns = Some(cells.len().clamp(1, TABLE_COLUMN_LIMIT));
        }
        for cell in cells {
            if self.cells.len() >= TABLE_CELL_LIMIT {
                self.is_truncated = true;
                return;
            }
            self.cells.push(cell.to_owned());
        }
    }

    fn into_block(self, steps: &mut usize) -> Block {
        let columns = self.columns.unwrap_or(1);
        let mut rows: Vec<Vec<Vec<Span>>> = self
            .cells
            .chunks(columns)
            .map(|row| {
                row.iter()
                    .map(|cell| parse_inline_counted(cell, steps))
                    .collect()
            })
            .collect();
        let header = if (self.has_implicit_header || self.has_explicit_header) && !rows.is_empty() {
            Some(rows.remove(0))
        } else {
            None
        };
        Block::Table {
            header,
            rows,
            is_truncated: self.is_truncated,
        }
    }
}

struct Parser {
    blocks: Vec<Block>,
    paragraph: Vec<String>,
    list: Option<(ListKind, Vec<ListItem>)>,
    code: Option<(Option<String>, Vec<String>)>,
    quote: Option<Vec<String>>,
    table: Option<TableRows>,
    is_in_comment: bool,
    pending: Pending,
    /// The zero-based index of the line being parsed.
    line: usize,
}

impl Parser {
    fn new() -> Self {
        Parser {
            blocks: Vec::new(),
            paragraph: Vec::new(),
            list: None,
            code: None,
            quote: None,
            table: None,
            is_in_comment: false,
            pending: Pending::None,
            line: 0,
        }
    }

    fn parse_line(&mut self, line: &str, steps: &mut usize) {
        let trimmed = line.trim();
        *steps = steps.saturating_add(line.len());
        if self.parse_table_line(trimmed, steps)
            || self.parse_code_line(line, trimmed, steps)
            || self.parse_quote_line(line, trimmed, steps)
            || self.parse_comment_line(trimmed)
            || self.parse_directive_line(trimmed, steps)
            || self.parse_heading_list_line(line, trimmed, steps)
        {
            return;
        }
        self.parse_paragraph_line(trimmed, steps);
    }

    /// Collect a line of an open table, or open one at `|===`.
    fn parse_table_line(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        let is_delimiter = is_table_delimiter(trimmed);
        if self.table.is_some() {
            if is_delimiter {
                if let Some(table) = self.table.take() {
                    let block = table.into_block(steps);
                    self.blocks.push(block);
                }
            } else if let Some(table) = self.table.as_mut() {
                table.push_line(trimmed, steps);
            }
            return true;
        }
        if !is_delimiter || self.code.is_some() || self.quote.is_some() || self.is_in_comment {
            return false;
        }
        flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
        flush_list(&mut self.list, &mut self.blocks);
        let has_explicit_header = matches!(
            std::mem::replace(&mut self.pending, Pending::None),
            Pending::TableHeader
        );
        self.table = Some(TableRows {
            has_explicit_header,
            ..TableRows::default()
        });
        true
    }

    fn parse_code_line(&mut self, line: &str, trimmed: &str, steps: &mut usize) -> bool {
        if self.code.is_none() {
            return false;
        }
        if is_delimiter(trimmed, '-', steps) || is_delimiter(trimmed, '.', steps) {
            if let Some((language, lines)) = self.code.take() {
                self.blocks.push(Block::Code { language, lines });
            }
        } else if let Some((_, lines)) = self.code.as_mut() {
            lines.push(line.to_owned());
        }
        true
    }

    fn parse_quote_line(&mut self, line: &str, trimmed: &str, steps: &mut usize) -> bool {
        if self.quote.is_none() {
            return false;
        }
        if is_delimiter(trimmed, '_', steps) {
            if let Some(lines) = self.quote.take() {
                self.blocks.push(Block::Quote(quote_lines(&lines, steps)));
            }
        } else if let Some(lines) = self.quote.as_mut() {
            lines.push(line.to_owned());
        }
        true
    }

    fn parse_comment_line(&mut self, trimmed: &str) -> bool {
        if !self.is_in_comment {
            return false;
        }
        if trimmed.starts_with("////") {
            self.is_in_comment = false;
        }
        true
    }

    fn parse_directive_line(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        if trimmed.is_empty() {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            return true;
        }
        if trimmed.starts_with("////") {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.is_in_comment = true;
            return true;
        }
        if trimmed.starts_with("//") {
            // A line comment is not rendered and does not end a paragraph.
            return true;
        }
        if is_delimiter(trimmed, '-', steps) || is_delimiter(trimmed, '.', steps) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            let language = match std::mem::replace(&mut self.pending, Pending::None) {
                Pending::Source(language) => language,
                Pending::None | Pending::Quote | Pending::Admonition(_) | Pending::TableHeader => {
                    None
                }
            };
            self.code = Some((language, Vec::new()));
            return true;
        }
        if is_delimiter(trimmed, '_', steps) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.quote = Some(Vec::new());
            return true;
        }
        self.parse_directive_tail(trimmed, steps)
    }

    fn parse_directive_tail(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        if is_delimiter(trimmed, '=', steps) || is_delimiter(trimmed, '*', steps) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            return true;
        }
        if trimmed == "'''" {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.blocks.push(Block::Rule);
            return true;
        }
        if let Some(attribute) = parse_attribute_line(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = attribute;
            return true;
        }
        if let Some((target, pin, caption)) = parse_image_macro(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.blocks.push(Block::Image {
                target,
                pin,
                caption,
            });
            return true;
        }
        if is_document_attribute(trimmed) || is_block_macro(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            return true;
        }
        false
    }

    fn parse_heading_list_line(&mut self, line: &str, trimmed: &str, steps: &mut usize) -> bool {
        if let Some((level, text)) = parse_heading(trimmed, steps) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.blocks.push(Block::Heading { level, text });
            return true;
        }
        if let Some((kind, depth, text)) = parse_list_item(line, steps) {
            self.parse_list_item(kind, depth, text, steps);
            return true;
        }
        if let Some((kind, text)) = parse_admonition(trimmed) {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            flush_list(&mut self.list, &mut self.blocks);
            self.pending = Pending::None;
            self.blocks.push(Block::Admonition {
                kind,
                spans: parse_inline_counted(text, steps),
            });
            return true;
        }
        false
    }

    fn parse_list_item(&mut self, kind: ListKind, depth: usize, text: &str, steps: &mut usize) {
        flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
        let (task, text) = match (kind, task_box(text)) {
            (ListKind::Bullets, Some((is_done, rest))) => (
                Some(Task {
                    is_done,
                    line: self.line,
                }),
                rest,
            ),
            _ => (None, text),
        };
        let item = ListItem {
            depth,
            spans: parse_inline_counted(text, steps),
            task,
        };
        match self.list.as_mut() {
            Some((current, items)) if *current == kind => {
                items.push(item);
            }
            _ => {
                flush_list(&mut self.list, &mut self.blocks);
                self.list = Some((kind, vec![item]));
            }
        }
    }

    fn parse_paragraph_line(&mut self, trimmed: &str, steps: &mut usize) {
        let admonition = match std::mem::replace(&mut self.pending, Pending::None) {
            Pending::Admonition(kind) => Some(kind),
            other => {
                self.pending = other;
                None
            }
        };
        flush_list(&mut self.list, &mut self.blocks);
        if let Some(kind) = admonition {
            flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
            self.blocks.push(Block::Admonition {
                kind,
                spans: parse_inline_counted(trimmed, steps),
            });
        } else {
            self.paragraph.push(trimmed.to_owned());
        }
    }

    fn finish(mut self, steps: &mut usize) -> Vec<Block> {
        flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
        flush_list(&mut self.list, &mut self.blocks);
        if let Some((_, lines)) = self.code {
            self.blocks.push(Block::Code {
                language: None,
                lines,
            });
        }
        if let Some(lines) = self.quote {
            self.blocks.push(Block::Quote(quote_lines(&lines, steps)));
        }
        if let Some(table) = self.table {
            self.blocks.push(table.into_block(steps));
        }
        self.blocks
    }
}

/// `|===` or a longer run of `=` after the `|`.
fn is_table_delimiter(trimmed: &str) -> bool {
    trimmed
        .strip_prefix('|')
        .is_some_and(|rest| rest.len() >= 3 && rest.bytes().all(|byte| byte == b'='))
}

/// A checklist box at the start of a list item's text and the text after it.
fn task_box(text: &str) -> Option<(bool, &str)> {
    let is_done = match text.get(..4)? {
        "[ ] " => false,
        "[x] " | "[X] " | "[*] " => true,
        _ => return None,
    };
    Some((is_done, text[4..].trim_start()))
}

fn quote_lines(lines: &[String], steps: &mut usize) -> Vec<Vec<Span>> {
    lines
        .iter()
        .map(|line| parse_inline_counted(line, steps))
        .filter(|spans| !spans.is_empty())
        .collect()
}

fn flush_paragraph(paragraph: &mut Vec<String>, blocks: &mut Vec<Block>, steps: &mut usize) {
    if paragraph.is_empty() {
        return;
    }
    let lines = std::mem::take(paragraph);
    let mut spans = Vec::with_capacity(lines.len());
    let mut buffer = String::new();
    for line in &lines {
        let is_hard_break = line.ends_with(" +");
        let text = if is_hard_break {
            line.trim_end_matches(" +")
        } else {
            line.as_str()
        };
        if !buffer.is_empty() {
            buffer.push(' ');
        }
        buffer.push_str(text);
        if is_hard_break {
            spans.extend(parse_inline_counted(&buffer, steps));
            spans.push(Span::LineBreak);
            buffer.clear();
        }
    }
    if !buffer.is_empty() {
        spans.extend(parse_inline_counted(&buffer, steps));
    }
    if !spans.is_empty() {
        blocks.push(Block::Paragraph(spans));
    }
}

fn flush_list(list: &mut Option<(ListKind, Vec<ListItem>)>, blocks: &mut Vec<Block>) {
    if let Some((kind, items)) = list.take()
        && !items.is_empty()
    {
        blocks.push(Block::List { kind, items });
    }
}

fn is_delimiter(line: &str, character: char, steps: &mut usize) -> bool {
    if line.len() < 4 {
        return false;
    }
    for candidate in line.chars() {
        *steps = steps.saturating_add(1);
        if candidate != character {
            return false;
        }
    }
    true
}

fn parse_heading(line: &str, steps: &mut usize) -> Option<(u8, String)> {
    let mut level = 0;
    for character in line.chars() {
        *steps = steps.saturating_add(1);
        if character != '=' {
            break;
        }
        level += 1;
    }
    if level == 0 || level > 6 {
        return None;
    }
    let rest = line.get(level..)?;
    let text = rest.trim();
    if text.is_empty() || !rest.starts_with(' ') {
        return None;
    }
    Some((u8::try_from(level).ok()?, text.to_owned()))
}

fn parse_list_item<'line>(
    line: &'line str,
    steps: &mut usize,
) -> Option<(ListKind, usize, &'line str)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let depth = (indent / 2).min(4);
    let marker = trimmed.chars().next()?;
    let mut count = 0;
    for character in trimmed.chars() {
        *steps = steps.saturating_add(1);
        if character != marker {
            break;
        }
        count += 1;
    }
    let rest = trimmed.get(count..)?;
    if !rest.starts_with(' ') {
        return None;
    }
    let text = rest.trim_start();
    if text.is_empty() {
        return None;
    }
    match marker {
        '*' if count <= 5 => Some((ListKind::Bullets, depth + count - 1, text)),
        '.' if count <= 5 => Some((ListKind::Ordered, depth + count - 1, text)),
        _ => None,
    }
}

fn parse_admonition(line: &str) -> Option<(AdmonitionKind, &str)> {
    for (prefix, kind) in [
        ("NOTE:", AdmonitionKind::Note),
        ("TIP:", AdmonitionKind::Tip),
        ("IMPORTANT:", AdmonitionKind::Important),
        ("WARNING:", AdmonitionKind::Warning),
        ("CAUTION:", AdmonitionKind::Caution),
    ] {
        if let Some(text) = line.strip_prefix(prefix) {
            let text = text.trim();
            if !text.is_empty() {
                return Some((kind, text));
            }
        }
    }
    None
}

fn parse_attribute_line(line: &str) -> Option<Pending> {
    if !line.starts_with('[') || !line.ends_with(']') {
        return None;
    }
    let inner = line.get(1..line.len() - 1)?.trim();
    if inner.eq_ignore_ascii_case("quote") {
        return Some(Pending::Quote);
    }
    if inner.eq_ignore_ascii_case("note") {
        return Some(Pending::Admonition(AdmonitionKind::Note));
    }
    if inner.eq_ignore_ascii_case("tip") {
        return Some(Pending::Admonition(AdmonitionKind::Tip));
    }
    if inner.eq_ignore_ascii_case("important") {
        return Some(Pending::Admonition(AdmonitionKind::Important));
    }
    if inner.eq_ignore_ascii_case("warning") {
        return Some(Pending::Admonition(AdmonitionKind::Warning));
    }
    if inner.eq_ignore_ascii_case("caution") {
        return Some(Pending::Admonition(AdmonitionKind::Caution));
    }
    if let Some(rest) = inner.strip_prefix("source") {
        let language = rest
            .split(',')
            .nth(1)
            .map(str::trim)
            .filter(|language| !language.is_empty())
            .map(str::to_owned);
        return Some(Pending::Source(language));
    }
    let has_header_option = inner.contains("%header")
        || inner.contains("options=\"header\"")
        || inner.contains("options=header");
    if has_header_option {
        return Some(Pending::TableHeader);
    }
    Some(Pending::None)
}

fn is_document_attribute(line: &str) -> bool {
    line.starts_with(':') && (line.ends_with(':') || line.contains(": "))
}

fn is_block_macro(line: &str) -> bool {
    ["include::", "image::", "ifdef::", "ifndef::", "endif::"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

/// Parse a single-line `image::TARGET[caption]` block without resolving any
/// filesystem path or URL. The pinned target grammar is owned by mneme-doc.
fn parse_image_macro(line: &str) -> Option<(String, Option<mneme_doc::SourcePin>, String)> {
    let (target, caption) = mneme_doc::images::parse_block(line)?;
    let target = if target.len() <= 128 {
        target.to_owned()
    } else {
        String::new()
    };
    let pin = mneme_doc::images::parse_target(&target).ok();
    Some((target, pin, caption.into_owned()))
}

/// Parse inline spans. Unknown or unterminated markup stays literal text.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn parse_inline(text: &str) -> Vec<Span> {
    let mut steps = 0;
    parse_inline_counted(text, &mut steps)
}

fn parse_inline_counted(text: &str, steps: &mut usize) -> Vec<Span> {
    let character_count = text.chars().count();
    *steps = steps.saturating_add(character_count);
    let mut characters = Vec::with_capacity(character_count);
    characters.extend(text.chars());
    let mut spans = Vec::with_capacity(characters.len());
    let mut text_run = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        *steps = steps.saturating_add(1);
        if characters[index] == '\\'
            && let Some(next) = characters.get(index + 1)
        {
            text_run.push(*next);
            index += 2;
            continue;
        }
        if let Some(next) =
            parse_inline_markup(&characters, index, &mut text_run, &mut spans, steps)
        {
            index = next;
            continue;
        }
        if let Some((target, next)) = parse_url(&characters, index, steps) {
            flush_text(&mut text_run, &mut spans);
            spans.push(Span::Link {
                label: target.clone(),
                target,
                wiki: false,
            });
            index = next;
            continue;
        }
        text_run.push(characters[index]);
        index += 1;
    }
    flush_text(&mut text_run, &mut spans);
    spans
}

fn parse_inline_markup(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    let character = characters[index];
    if character == '`'
        && let Some(end) = find_unescaped(characters, index + 1, '`', steps)
    {
        flush_text(text_run, spans);
        spans.push(Span::Code(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    if character == '*'
        && characters.get(index + 1) != Some(&'*')
        && let Some(end) = find_unescaped(characters, index + 1, '*', steps)
    {
        flush_text(text_run, spans);
        spans.push(Span::Strong(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    if character == '_'
        && let Some(end) = find_unescaped(characters, index + 1, '_', steps)
    {
        flush_text(text_run, spans);
        spans.push(Span::Emphasis(characters[index + 1..end].iter().collect()));
        return Some(end + 1);
    }
    parse_inline_link(characters, index, text_run, spans, steps)
}

fn parse_inline_link(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if characters[index] == '['
        && characters.get(index + 1) == Some(&'[')
        && let Some(end) = find_wiki_end(characters, index + 2, steps)
    {
        let raw: String = characters[index + 2..end].iter().collect();
        if let Some((target, label)) = split_wiki_target(&raw) {
            flush_text(text_run, spans);
            spans.push(Span::Link {
                label,
                target,
                wiki: true,
            });
            return Some(end + 2);
        }
    }
    if characters[index] == 'l' && starts_with(characters, index, "link:", steps) {
        let rest_index = index + "link:".chars().count();
        if let Some((target, label, next)) = parse_link_macro(characters, rest_index, steps) {
            flush_text(text_run, spans);
            spans.push(Span::Link {
                label,
                target,
                wiki: false,
            });
            return Some(next);
        }
    }
    None
}

fn parse_url(characters: &[char], start: usize, steps: &mut usize) -> Option<(String, usize)> {
    if characters[start] != 'h'
        || !(starts_with(characters, start, "http://", steps)
            || starts_with(characters, start, "https://", steps))
    {
        return None;
    }
    let mut end = start;
    while end < characters.len()
        && !characters[end].is_whitespace()
        && characters[end] != ']'
        && characters[end] != ')'
    {
        *steps = steps.saturating_add(1);
        end += 1;
    }
    let target: String = characters[start..end].iter().collect();
    (!target.is_empty()).then_some((target, end))
}

fn starts_with(characters: &[char], start: usize, prefix: &str, steps: &mut usize) -> bool {
    for (index, expected) in (start..).zip(prefix.chars()) {
        *steps = steps.saturating_add(1);
        if characters.get(index) != Some(&expected) {
            return false;
        }
    }
    true
}

fn flush_text(text: &mut String, spans: &mut Vec<Span>) {
    if !text.is_empty() {
        spans.push(Span::Text(std::mem::take(text)));
    }
}

fn find_unescaped(
    characters: &[char],
    start: usize,
    needle: char,
    steps: &mut usize,
) -> Option<usize> {
    let mut index = start;
    while index < characters.len() {
        *steps = steps.saturating_add(1);
        if characters[index] == '\\' {
            index += 2;
            continue;
        }
        if characters[index] == needle {
            return if index == start { None } else { Some(index) };
        }
        index += 1;
    }
    None
}

fn find_wiki_end(characters: &[char], start: usize, steps: &mut usize) -> Option<usize> {
    let mut index = start;
    while index + 1 < characters.len() {
        *steps = steps.saturating_add(1);
        if characters[index] == ']' && characters[index + 1] == ']' {
            return if index == start { None } else { Some(index) };
        }
        if characters[index] == '[' {
            return None;
        }
        index += 1;
    }
    None
}

fn split_wiki_target(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    // An AsciiDoc inline anchor is `[[id,text]]`; only a pipe introduces an
    // alias in this subset, so a comma without an alias stays an anchor.
    if raw.contains(',') && !raw.contains('|') {
        return None;
    }
    let (target, label) = match raw.split_once('|') {
        Some((target, label)) => (target.trim(), label.trim()),
        None => (raw, raw),
    };
    // The heading after `#` stays in the target, as in Markdown notes, so the
    // link opens at that heading and its hover card shows that section.
    let (note, heading) = target
        .split_once('#')
        .map_or((target, ""), |(note, heading)| {
            (note.trim(), heading.trim())
        });
    if note.is_empty() {
        return None;
    }
    let target = if heading.is_empty() {
        note.to_owned()
    } else {
        format!("{note}#{heading}")
    };
    let label = if label.is_empty() {
        target.clone()
    } else {
        label.to_owned()
    };
    Some((target, label))
}

/// Parse `link:TARGET[LABEL]`.
///
/// The label scan stops at the next `[`, at a line break, and at
/// [`LINK_LABEL_LIMIT`] characters. Without that bound a source made of
/// unclosed `link:a[` runs made each attempt scan to the end of the text,
/// which is quadratic in the input length (DesktopAudit-6).
fn parse_link_macro(
    characters: &[char],
    start: usize,
    steps: &mut usize,
) -> Option<(String, String, usize)> {
    let mut index = start;
    while index < characters.len() && characters[index] != '[' {
        *steps = steps.saturating_add(1);
        if characters[index].is_whitespace() {
            return None;
        }
        index += 1;
    }
    if index >= characters.len() {
        return None;
    }
    let target: String = characters[start..index].iter().collect();
    let label_start = index + 1;
    let mut end = label_start;
    while end < characters.len() && end - label_start <= LINK_LABEL_LIMIT {
        *steps = steps.saturating_add(1);
        if characters[end] == ']' {
            break;
        }
        if characters[end] == '[' || characters[end] == '\n' {
            return None;
        }
        end += 1;
    }
    if end >= characters.len() || end - label_start > LINK_LABEL_LIMIT {
        return None;
    }
    let label: String = characters[label_start..end].iter().collect();
    let label = if label.trim().is_empty() {
        target.clone()
    } else {
        label
    };
    Some((target, label, end + 1))
}

#[cfg(test)]
mod tests {
    // Fixture assertions fail by panic here, not in a production path.
    #![allow(clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn parses_headings_paragraphs_lists_and_code() {
        let source = "\
= Kickoff
:toc:

Intro line
wrapped over two lines.

== Section

* first
** nested
. ordered

[source,rust]
----
let x = 1;
* not emphasis
----
";
        let blocks = parse(source);
        assert!(matches!(
            &blocks[0],
            Block::Heading { level: 1, text } if text == "Kickoff"
        ));
        assert!(
            matches!(&blocks[1], Block::Paragraph(spans) if matches!(&spans[0], Span::Text(text) if text == "Intro line wrapped over two lines."))
        );
        assert!(matches!(
            &blocks[2],
            Block::Heading { level: 2, text } if text == "Section"
        ));
        match &blocks[3] {
            Block::List { kind, items } => {
                assert_eq!(*kind, ListKind::Bullets);
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].depth, 0);
                assert_eq!(items[1].depth, 1);
            }
            other => panic!("expected bullet list, got {other:?}"),
        }
        match &blocks[4] {
            Block::List { kind, items } => {
                assert_eq!(*kind, ListKind::Ordered);
                assert_eq!(items.len(), 1);
            }
            other => panic!("expected ordered list, got {other:?}"),
        }
        match &blocks[5] {
            Block::Code { language, lines } => {
                assert_eq!(language.as_deref(), Some("rust"));
                assert_eq!(
                    lines,
                    &vec!["let x = 1;".to_owned(), "* not emphasis".to_owned()]
                );
            }
            other => panic!("expected code block, got {other:?}"),
        }
    }

    #[test]
    fn parses_quotes_admonitions_and_rules() {
        let source = "\
NOTE: read this first

[quote]
____
quoted words
____

'''
";
        let blocks = parse(source);
        assert!(matches!(
            &blocks[0],
            Block::Admonition { kind: AdmonitionKind::Note, spans }
                if matches!(&spans[0], Span::Text(text) if text == "read this first")
        ));
        match &blocks[1] {
            Block::Quote(lines) => assert_eq!(lines.len(), 1),
            other => panic!("expected quote, got {other:?}"),
        }
        assert_eq!(blocks[2], Block::Rule);
    }

    #[test]
    fn parses_inline_spans_and_wiki_links() {
        let spans = parse_inline(
            "a *strong* _soft_ `code` [[Note|alias]] link:https://x.test[site] https://y.test",
        );
        assert_eq!(
            spans,
            vec![
                Span::Text("a ".to_owned()),
                Span::Strong("strong".to_owned()),
                Span::Text(" ".to_owned()),
                Span::Emphasis("soft".to_owned()),
                Span::Text(" ".to_owned()),
                Span::Code("code".to_owned()),
                Span::Text(" ".to_owned()),
                Span::Link {
                    label: "alias".to_owned(),
                    target: "Note".to_owned(),
                    wiki: true
                },
                Span::Text(" ".to_owned()),
                Span::Link {
                    label: "site".to_owned(),
                    target: "https://x.test".to_owned(),
                    wiki: false
                },
                Span::Text(" ".to_owned()),
                Span::Link {
                    label: "https://y.test".to_owned(),
                    target: "https://y.test".to_owned(),
                    wiki: false
                }
            ]
        );
    }

    #[test]
    fn comment_blocks_and_unsupported_macros_do_not_leak_content() {
        let source = "\
////
hidden comment
////
image::photo.png[]

Visible
";
        let blocks = parse(source);
        assert_eq!(blocks.len(), 2);
        assert!(
            matches!(&blocks[0], Block::Image { pin: None, caption, .. } if caption.is_empty())
        );
        assert!(matches!(&blocks[1], Block::Paragraph(spans)
            if matches!(&spans[0], Span::Text(text) if text == "Visible")));
    }

    #[test]
    fn parses_canonical_pinned_image_with_authored_caption() {
        let pin = mneme_doc::SourcePin {
            source: mneme_core::RecordId::from_bytes([0x31; 16]),
            revision: mneme_core::RevisionId::from_bytes([0x42; 16]),
        };
        let target = mneme_doc::images::target(pin);
        let blocks = parse(&format!("image::{target}[a caption]"));
        assert!(matches!(
            blocks.as_slice(),
            [Block::Image {
                pin: Some(parsed),
                caption,
                ..
            }] if *parsed == pin && caption == "a caption"
        ));
    }

    #[test]
    fn invalid_image_target_keeps_caption_as_an_unavailable_block() {
        let blocks = parse("image::file:///tmp/photo.png[local photo]");
        assert!(matches!(
            blocks.as_slice(),
            [Block::Image {
                pin: None,
                caption,
                ..
            }] if caption == "local photo"
        ));
    }

    #[test]
    fn image_caption_escapes_closing_brackets_without_expanding() {
        let pin = mneme_doc::SourcePin {
            source: mneme_core::RecordId::from_bytes([0x51; 16]),
            revision: mneme_core::RevisionId::from_bytes([0x62; 16]),
        };
        let macro_line = format!(
            "image::{}[caption \\] with \\\\]",
            mneme_doc::images::target(pin)
        );
        let blocks = parse(&macro_line);
        assert!(matches!(
            blocks.as_slice(),
            [Block::Image { caption, .. }] if caption == "caption ] with \\"
        ));
    }

    #[test]
    fn unclosed_link_macros_parse_in_linear_steps() {
        // DesktopAudit-6: `link:a[` repeated had each attempt scan to the end
        // of the text, so 100 KB of it cost on the order of 1e9 inner steps.
        let unit = "link:a[";
        let small = unit.repeat(2_500);
        let large = unit.repeat(25_000);
        let small_steps = parse_reporting(&small).steps;
        let large_steps = parse_reporting(&large).steps;
        assert!(
            small_steps <= small.len().saturating_mul(12),
            "small input took {small_steps} steps for {} bytes",
            small.len()
        );
        assert!(
            large_steps <= large.len().saturating_mul(12),
            "100 KB input took {large_steps} steps for {} bytes",
            large.len()
        );
        // Ten times the input must not cost a hundred times the work.
        assert!(
            large_steps <= small_steps.saturating_mul(20),
            "steps grew superlinearly: {small_steps} then {large_steps}"
        );
    }

    #[test]
    fn unclosed_link_macro_content_stays_literal_text() {
        let source = "see link:a[ and link:b[tail";
        let blocks = parse(source);
        assert_eq!(blocks.len(), 1);
        assert!(
            matches!(&blocks[0], Block::Paragraph(spans)
                if spans.iter().all(|span| !matches!(span, Span::Link { .. }))),
            "an unclosed link macro must not become a link: {blocks:?}"
        );
    }

    #[test]
    fn bounded_link_macro_still_parses() {
        let spans = parse_inline("see link:https://x.test[label] now");
        assert!(spans.iter().any(|span| matches!(
            span,
            Span::Link { label, target, wiki }
                if label == "label" && target == "https://x.test" && !*wiki
        )));
        let long_label = "a".repeat(LINK_LABEL_LIMIT + 1);
        // A non-URL target keeps the assertion about the macro bound: with a
        // URL target the bare `https://…` run would still be autolinked, which
        // is correct behaviour but proves nothing about the label bound.
        let source = format!("link:target[{long_label}]");
        let spans = parse_inline(&source);
        assert!(
            spans.iter().all(|span| !matches!(span, Span::Link { .. })),
            "a label beyond the bound is not a link: {spans:?}"
        );
        assert!(
            spans.iter().any(|span| matches!(
                span,
                Span::Text(text) if text.contains("link:target[")
            )),
            "the over-long macro must stay literal text: {spans:?}"
        );
    }

    /// One table row: a list of inline cells.
    type Row = Vec<Vec<Span>>;

    fn table(source: &str) -> (Option<Row>, Vec<Row>, bool) {
        match parse(source).into_iter().next() {
            Some(Block::Table {
                header,
                rows,
                is_truncated,
            }) => (header, rows, is_truncated),
            other => panic!("expected a table, got {other:?}"),
        }
    }

    fn cell_text(cell: &[Span]) -> String {
        cell.iter()
            .map(|span| match span {
                Span::Text(text) | Span::Strong(text) | Span::Emphasis(text) | Span::Code(text) => {
                    text.clone()
                }
                Span::Link { label, .. } => label.clone(),
                Span::LineBreak => " ".to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_table_takes_its_columns_from_the_first_row_and_an_implicit_header() {
        let (header, rows, is_truncated) =
            table("|===\n| Name | Owner\n\n| Plan | *Ann*\n| Ship\n| Bo\ncontinued\n|===\n");
        let header = header.expect("implicit header");
        assert_eq!(cell_text(&header[1]), "Owner");
        assert_eq!(rows.len(), 2);
        assert!(matches!(&rows[0][1][0], Span::Strong(text) if text == "Ann"));
        assert_eq!(cell_text(&rows[1][1]), "Bo continued");
        assert!(!is_truncated);
        let (no_header, body, _) = table("|===\n| a | b\n| c | d\n|===");
        assert!(no_header.is_none());
        assert_eq!(body.len(), 2);
        let (explicit, _, _) = table("[%header]\n|===\n| a | b\n| c | d\n|===");
        assert!(explicit.is_some());
    }

    #[test]
    fn an_oversized_table_is_cut_and_labelled() {
        let source = format!("|===\n{}|===\n", "| x\n".repeat(TABLE_CELL_LIMIT + 3));
        let (_, rows, is_truncated) = table(&source);
        assert_eq!(rows.len(), TABLE_CELL_LIMIT);
        assert!(is_truncated);
    }

    #[test]
    fn checklist_items_carry_their_state_and_source_line() {
        let blocks = parse("= Tasks\n\n* [ ] write\n* [x] test\n* plain\n. [ ] ordered\n");
        let Some(Block::List { items, .. }) = blocks.get(1) else {
            panic!("expected a list, got {blocks:?}");
        };
        assert_eq!(
            items[0].task,
            Some(Task {
                is_done: false,
                line: 2
            })
        );
        assert_eq!(
            items[1].task,
            Some(Task {
                is_done: true,
                line: 3
            })
        );
        assert_eq!(items[2].task, None);
        assert!(matches!(&items[0].spans[0], Span::Text(text) if text == "write"));
        let Some(Block::List { items: ordered, .. }) = blocks.get(2) else {
            panic!("expected an ordered list, got {blocks:?}");
        };
        assert_eq!(ordered[0].task, None, "only bullets are checklists");
    }

    #[test]
    fn line_comments_are_hidden_and_keep_the_paragraph_together() {
        let blocks = parse("first line\n// hidden note\nsecond line\n");
        assert_eq!(blocks.len(), 1, "{blocks:?}");
        assert!(matches!(
            &blocks[0],
            Block::Paragraph(spans)
                if matches!(&spans[0], Span::Text(text) if text == "first line second line")
        ));
    }
}
