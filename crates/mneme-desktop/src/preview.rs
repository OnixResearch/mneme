//! A bounded, safe AsciiDoc-subset and Markdown reading view.
//!
//! This is presentation state for the desktop shell, not a canonical document
//! parser. It recognizes the subset documented in the notes shell and skips
//! unsupported constructs without emitting raw markup or executing anything.
//! [`parse_in`] reads a note in its own format; Markdown is read by the
//! `markdown` submodule into the same blocks.
#![forbid(unsafe_code)]

mod blocks;
pub mod export;
mod markdown;
pub mod pointer;
pub mod queries;
pub mod rich;
pub mod transclusion;
pub mod view;
pub use blocks::parse_inline;
use blocks::*;

/// Sources above this bound are not previewed; the editor still shows them.
pub const PREVIEW_SOURCE_LIMIT: usize = 512 * 1024;
const FALLBACK_SOURCE_LIMIT: usize = 4096;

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

struct RawParse {
    blocks: Vec<Block>,
    steps: usize,
    footnotes: Vec<FootnoteDefinition>,
}

struct FootnoteDefinition {
    label: String,
    text: String,
}

/// One rendered reading block.
#[derive(Clone, Debug, PartialEq, Eq)]
// Every supported block must be handled by each renderer and exporter.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
        highlighted: Option<Vec<Vec<rich::code::Span>>>,
        highlight_error: Option<String>,
    },
    Math {
        source: String,
        layout: Result<rich::math::Layout, String>,
        is_display: bool,
    },
    Diagram {
        source: String,
        drawing: Result<rich::diagram::Drawing, String>,
    },
    Footnotes {
        entries: Vec<FootnoteEntry>,
    },
    Fallback {
        source: String,
        reason: String,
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
    /// An AsciiDoc `[mneme-query, ...]` Datalog query block (standing or inline).
    Query {
        key: String,
        spec: Result<mneme_doc::datalog::QuerySpec, String>,
        body: Option<String>,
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
    ///
    /// The shared half of the block's inline-span projection; a new
    /// span-bearing variant joins this and [`Self::for_each_span_list`].
    fn has_span(&self, is_link: impl Fn(&Span) -> bool) -> bool {
        match self {
            Block::Paragraph(spans) | Block::Admonition { spans, .. } => spans.iter().any(&is_link),
            Block::List { items, .. } => items.iter().any(|item| item.spans.iter().any(&is_link)),
            Block::Quote(lines) => lines.iter().flatten().any(&is_link),
            Block::Table { header, rows, .. } => {
                header.iter().chain(rows).flatten().flatten().any(&is_link)
            }
            Block::Heading { .. }
            | Block::Code { .. }
            | Block::Math { .. }
            | Block::Diagram { .. }
            | Block::Footnotes { .. }
            | Block::Fallback { .. }
            | Block::Image { .. }
            | Block::Rule
            | Block::Embed { .. }
            | Block::View { .. }
            | Block::Query { .. } => false,
        }
    }

    /// Visit each inline span list the block owns, in source order.
    ///
    /// The exclusive half of the block's inline-span projection, so footnote
    /// numbering and `((id))` relabelling reach the spans without repeating
    /// the variant match; a new span-bearing variant joins this and
    /// [`Self::has_span`].
    fn for_each_span_list(&mut self, mut visit: impl FnMut(&mut Vec<Span>)) {
        match self {
            Block::Paragraph(spans) | Block::Admonition { spans, .. } => visit(spans),
            Block::List { items, .. } => {
                for item in items {
                    visit(&mut item.spans);
                }
            }
            Block::Quote(lines) => {
                for spans in lines {
                    visit(spans);
                }
            }
            Block::Table { header, rows, .. } => {
                for cell in header.iter_mut().flatten() {
                    visit(cell);
                }
                for cell in rows.iter_mut().flatten() {
                    visit(cell);
                }
            }
            Block::Heading { .. }
            | Block::Code { .. }
            | Block::Math { .. }
            | Block::Diagram { .. }
            | Block::Footnotes { .. }
            | Block::Fallback { .. }
            | Block::Image { .. }
            | Block::Rule
            | Block::Embed { .. }
            | Block::View { .. }
            | Block::Query { .. } => {}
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
    /// The zero-based source line of the item's marker.
    pub line: usize,
}

/// A checklist box and the source line that toggles it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    pub is_done: bool,
    /// The zero-based source line of the item.
    pub line: usize,
}

/// One numbered note linked from a footnote reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FootnoteEntry {
    pub label: String,
    pub number: u32,
    pub text: String,
    pub source: String,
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
    Math {
        source: String,
        layout: Result<rich::math::Layout, String>,
    },
    FootnoteReference {
        label: String,
        source: String,
        body: Option<String>,
        number: Option<u32>,
        reason: Option<String>,
    },
    LineBreak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    None,
    Quote,
    Source(Option<String>),
    Math(String),
    Admonition(AdmonitionKind),
    TableHeader,
    Query {
        raw: String,
        spec: Result<mneme_doc::datalog::QuerySpec, String>,
    },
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
    /// Whether an empty source-only part is consumed syntax, not visible text.
    pub is_hidden: bool,
}

/// Parse a note in its format part by part, as its rendered view edits it
/// (see [`mneme_notes::editing::outline::parts`]).
pub fn parse_parts(format: mneme_notes::Format, source: &str) -> Rendered {
    if source.len() > PREVIEW_SOURCE_LIMIT {
        return Rendered {
            blocks: vec![source_fallback(source)],
            parts: vec![Part {
                lines: 0..0,
                blocks: 0..1,
                is_hidden: false,
            }],
        };
    }
    // The parts count lines as the notes core splits them, so a bare `\r`
    // ends a line here too.
    let lines: Vec<&str> = mneme_notes::lines::of(source)
        .map(mneme_notes::lines::without_ending)
        .collect();
    let ranges = mneme_notes::editing::outline::parts(source, format);
    let mut rendered = Rendered {
        blocks: Vec::with_capacity(ranges.len()),
        parts: Vec::with_capacity(ranges.len()),
    };
    let mut footnotes = Vec::new();
    let mut steps = 0usize;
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
        let parsed = parse_raw_in(format, &text);
        steps = steps.saturating_add(parsed.steps);
        let is_hidden = parsed.blocks.is_empty() && !parsed.footnotes.is_empty();
        let remaining_footnotes = lines.len().saturating_sub(footnotes.len());
        let footnote_count = parsed.footnotes.len().min(remaining_footnotes);
        footnotes.reserve(footnote_count);
        footnotes.extend(parsed.footnotes.into_iter().take(footnote_count));
        rendered.blocks.extend(
            parsed
                .blocks
                .into_iter()
                .map(|block| shifted(block, first_line)),
        );
        rendered.parts.push(Part {
            lines: range,
            blocks: first..rendered.blocks.len(),
            is_hidden,
        });
    }
    finalize_footnotes(&mut rendered.blocks, footnotes, &mut steps);
    if let Some(last) = rendered.parts.last_mut() {
        last.blocks.end = rendered.blocks.len();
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
            line: item.line.saturating_add(by),
        })
        .collect();
    Block::List { kind, items }
}

/// Parse a note's source in its format and report the scanner work it took.
pub fn parse_reporting_in(format: mneme_notes::Format, source: &str) -> ParseOutcome {
    if source.len() > PREVIEW_SOURCE_LIMIT {
        return ParseOutcome {
            blocks: vec![source_fallback(source)],
            steps: FALLBACK_SOURCE_LIMIT,
        };
    }
    let mut parsed = parse_raw_in(format, source);
    finalize_footnotes(&mut parsed.blocks, parsed.footnotes, &mut parsed.steps);
    ParseOutcome {
        blocks: parsed.blocks,
        steps: parsed.steps,
    }
}

/// Parse the documented subset and report the scanner work it took.
///
/// The step count grows linearly with the source length: every scanner loop
/// counts the characters it examines, so an unclosed markup run cannot hide a
/// quadratic scan behind a fast small input.
pub fn parse_reporting(source: &str) -> ParseOutcome {
    if source.len() > PREVIEW_SOURCE_LIMIT {
        return ParseOutcome {
            blocks: vec![source_fallback(source)],
            steps: FALLBACK_SOURCE_LIMIT,
        };
    }
    let mut parsed = parse_raw(source);
    finalize_footnotes(&mut parsed.blocks, parsed.footnotes, &mut parsed.steps);
    ParseOutcome {
        blocks: parsed.blocks,
        steps: parsed.steps,
    }
}

fn source_fallback(source: &str) -> Block {
    let snippet: String = source.chars().take(FALLBACK_SOURCE_LIMIT).collect();
    Block::Fallback {
        source: snippet,
        reason: format!(
            "preview source limit reached; showing the first {FALLBACK_SOURCE_LIMIT} characters"
        ),
    }
}

fn parse_raw_in(format: mneme_notes::Format, source: &str) -> RawParse {
    match format {
        mneme_notes::Format::AsciiDoc => parse_raw(source),
        mneme_notes::Format::Markdown => markdown::parse(source),
    }
}

fn parse_raw(source: &str) -> RawParse {
    let mut parser = Parser::new();
    let mut steps = 0;
    let line_count = source.lines().count();
    parser.blocks.reserve(line_count);
    parser.paragraph.reserve(line_count);
    for (index, line) in source.lines().enumerate() {
        parser.line = index;
        parser.parse_line(line, &mut steps);
    }
    let (blocks, footnotes) = parser.finish(&mut steps);
    RawParse {
        blocks,
        steps,
        footnotes,
    }
}

const FOOTNOTE_LIMIT: usize = 2048;

fn finalize_footnotes(
    blocks: &mut Vec<Block>,
    definitions: Vec<FootnoteDefinition>,
    steps: &mut usize,
) {
    let source_by_label = footnote_sources(&definitions, steps);
    let mut number_by_label = std::collections::BTreeMap::new();
    let mut entries = Vec::with_capacity(definitions.len().min(FOOTNOTE_LIMIT));
    for block in blocks.iter_mut() {
        visit_spans(block, &mut |span| {
            *steps = steps.saturating_add(1);
            finalize_footnote_reference(span, &source_by_label, &mut number_by_label, &mut entries);
        });
    }
    append_unreferenced_footnotes(definitions, &mut number_by_label, &mut entries);
    if !entries.is_empty() {
        blocks.push(Block::Footnotes { entries });
    }
}

fn footnote_sources(
    definitions: &[FootnoteDefinition],
    steps: &mut usize,
) -> std::collections::BTreeMap<String, String> {
    let mut source_by_label = std::collections::BTreeMap::new();
    for definition in definitions {
        *steps = steps.saturating_add(definition.label.len().saturating_add(definition.text.len()));
        source_by_label
            .entry(definition.label.clone())
            .or_insert_with(|| definition.text.clone());
    }
    source_by_label
}

fn finalize_footnote_reference(
    span: &mut Span,
    source_by_label: &std::collections::BTreeMap<String, String>,
    number_by_label: &mut std::collections::BTreeMap<String, u32>,
    entries: &mut Vec<FootnoteEntry>,
) {
    let Span::FootnoteReference {
        label,
        source,
        body,
        number,
        reason,
    } = span
    else {
        return;
    };
    if body.is_none() && reason.is_some() {
        return;
    }
    if body.is_some() && entries.len() >= FOOTNOTE_LIMIT {
        *number = None;
        *reason = Some("footnote limit reached".to_owned());
        return;
    }
    if let Some(text) = body.clone() {
        let Some(note_number) = footnote_number(entries.len()) else {
            *number = None;
            *reason = Some("footnote limit reached".to_owned());
            return;
        };
        let key = format!("@inline:{note_number}");
        *label = key.clone();
        *number = Some(note_number);
        *reason = None;
        number_by_label.insert(key.clone(), note_number);
        entries.push(FootnoteEntry {
            label: key,
            number: note_number,
            text,
            source: source.to_string(),
        });
        return;
    }
    if let Some(note_number) = number_by_label.get(label).copied() {
        *number = Some(note_number);
        *reason = None;
        return;
    }
    if entries.len() >= FOOTNOTE_LIMIT {
        *number = None;
        *reason = Some("footnote limit reached".to_owned());
        return;
    }
    let Some(text) = source_by_label.get(label).cloned() else {
        *number = None;
        *reason = Some(format!("footnote definition {label:?} was not found"));
        return;
    };
    let Some(note_number) = footnote_number(entries.len()) else {
        *number = None;
        *reason = Some("footnote limit reached".to_owned());
        return;
    };
    number_by_label.insert(label.clone(), note_number);
    *number = Some(note_number);
    *reason = None;
    entries.push(FootnoteEntry {
        label: label.clone(),
        number: note_number,
        text,
        source: source.to_string(),
    });
}

fn footnote_number(entry_count: usize) -> Option<u32> {
    let next = entry_count.checked_add(1)?;
    u32::try_from(next).ok()
}

fn append_unreferenced_footnotes(
    definitions: Vec<FootnoteDefinition>,
    number_by_label: &mut std::collections::BTreeMap<String, u32>,
    entries: &mut Vec<FootnoteEntry>,
) {
    for definition in definitions {
        if entries.len() >= FOOTNOTE_LIMIT {
            break;
        }
        if number_by_label.contains_key(&definition.label) {
            continue;
        }
        let Some(note_number) = footnote_number(entries.len()) else {
            break;
        };
        number_by_label.insert(definition.label.clone(), note_number);
        entries.push(FootnoteEntry {
            source: format!("[^{}]:", definition.label),
            label: definition.label,
            number: note_number,
            text: definition.text,
        });
    }
}

fn visit_spans(block: &mut Block, visit: &mut impl FnMut(&mut Span)) {
    block.for_each_span_list(|spans| {
        for span in spans {
            visit(span);
        }
    });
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
    query_body: Option<(
        String,
        Result<mneme_doc::datalog::QuerySpec, String>,
        Vec<String>,
    )>,
    math: Option<(String, Vec<String>)>,
    quote: Option<Vec<String>>,
    table: Option<TableRows>,
    is_in_comment: bool,
    pending: Pending,
    footnotes: Vec<FootnoteDefinition>,
    /// The zero-based index of the line being parsed.
    line: usize,
}

/// One source line: its raw text and the trimmed form the parser matches.
#[derive(Clone, Copy)]
struct Line<'a> {
    raw: &'a str,
    trimmed: &'a str,
}

impl<'a> Line<'a> {
    fn new(raw: &'a str) -> Self {
        Self {
            raw,
            trimmed: raw.trim(),
        }
    }
}

/// The fence language a pending source fence names, consuming the pending
/// state.
///
/// Every other pending state names no fence language; it is consumed so a
/// stale attribute cannot carry into the fence that follows.
fn take_pending_language(pending: &mut Pending) -> Option<String> {
    let Pending::Source(language) = std::mem::replace(pending, Pending::None) else {
        return None;
    };
    language
}

impl Parser {
    fn new() -> Self {
        Parser {
            blocks: Vec::new(),
            paragraph: Vec::new(),
            list: None,
            code: None,
            query_body: None,
            math: None,
            quote: None,
            table: None,
            is_in_comment: false,
            pending: Pending::None,
            footnotes: Vec::new(),
            line: 0,
        }
    }

    fn parse_line(&mut self, source: &str, steps: &mut usize) {
        let line = Line::new(source);
        *steps = steps.saturating_add(line.raw.len());
        if self.parse_open_line(line, steps) {
            return;
        }
        if !is_delimiter(line.trimmed, '-', steps) && !line.trimmed.starts_with("//") {
            self.flush_pending_query();
        }
        if self.parse_directive_line(line.trimmed, steps) {
            return;
        }
        // An inline `[[id]]` anchor names the block; only its text shows.
        let shown = mneme_notes::linking::blocks::without_anchor(line.raw);
        if self.parse_heading_list_line(&shown, shown.trim(), steps) {
            return;
        }
        self.parse_paragraph_line(shown.trim(), steps);
    }

    /// Collect a line of an open block, or open one, in parse order.
    fn parse_open_line(&mut self, line: Line<'_>, steps: &mut usize) -> bool {
        self.parse_math_line(line.raw, line.trimmed, steps)
            || self.parse_table_line(line.trimmed, steps)
            || self.parse_query_body_line(line, steps)
            || self.parse_code_line(line.raw, line.trimmed, steps)
            || self.parse_quote_line(line.raw, line.trimmed, steps)
            || self.parse_comment_line(line.trimmed)
    }

    fn parse_math_line(&mut self, line: &str, trimmed: &str, steps: &mut usize) -> bool {
        if let Some((_, lines)) = self.math.as_mut() {
            if is_delimiter(trimmed, '+', steps) {
                if let Some((kind, lines)) = self.math.take() {
                    self.blocks.push(math_block(&kind, &lines, steps, false));
                }
            } else {
                lines.push(line.to_owned());
            }
            return true;
        }
        if !is_delimiter(trimmed, '+', steps) {
            return false;
        }
        let Pending::Math(kind) = std::mem::replace(&mut self.pending, Pending::None) else {
            return false;
        };
        flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
        flush_list(&mut self.list, &mut self.blocks);
        self.math = Some((kind, Vec::new()));
        true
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

    fn flush_pending_query(&mut self) {
        if matches!(self.pending, Pending::Query { .. })
            && let Pending::Query { raw, spec } =
                std::mem::replace(&mut self.pending, Pending::None)
        {
            self.blocks.push(Block::Query {
                key: raw,
                spec,
                body: None,
            });
        }
    }

    fn parse_query_body_line(&mut self, line: Line<'_>, steps: &mut usize) -> bool {
        if self.query_body.is_none() {
            return false;
        }
        if is_delimiter(line.trimmed, '-', steps) {
            if let Some((raw, spec, lines)) = self.query_body.take() {
                let body_text = lines.join("\n");
                let key = format!("{raw}\n----\n{body_text}\n----");
                self.blocks.push(Block::Query {
                    key,
                    spec,
                    body: Some(body_text),
                });
            }
        } else if let Some((_, _, lines)) = self.query_body.as_mut() {
            lines.push(line.raw.to_owned());
        }
        true
    }

    fn parse_code_line(&mut self, line: &str, trimmed: &str, steps: &mut usize) -> bool {
        if self.code.is_none() {
            return false;
        }
        if is_delimiter(trimmed, '-', steps) || is_delimiter(trimmed, '.', steps) {
            if let Some((language, lines)) = self.code.take() {
                self.blocks.push(code_block(language, lines, steps));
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
            self.flush_open_blocks(steps);
            self.is_in_comment = true;
            return true;
        }
        if trimmed.starts_with("//") {
            // A line comment is not rendered and does not end a paragraph.
            return true;
        }
        if self.parse_delimiter_directive(trimmed, steps) {
            return true;
        }
        self.parse_directive_tail(trimmed, steps)
    }

    /// The open code fence, query body fence or quote fence a delimiter starts.
    fn parse_delimiter_directive(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        if is_delimiter(trimmed, '-', steps) || is_delimiter(trimmed, '.', steps) {
            self.flush_open_blocks(steps);
            if is_delimiter(trimmed, '-', steps) && matches!(self.pending, Pending::Query { .. }) {
                self.open_query_body();
                return true;
            }
            let language = take_pending_language(&mut self.pending);
            self.code = Some((language, Vec::new()));
            return true;
        }
        if is_delimiter(trimmed, '_', steps) {
            self.flush_open_blocks(steps);
            self.pending = Pending::None;
            self.quote = Some(Vec::new());
            return true;
        }
        false
    }

    /// Start collecting the body of a pending query.
    fn open_query_body(&mut self) {
        let Pending::Query { raw, spec } = std::mem::replace(&mut self.pending, Pending::None)
        else {
            return;
        };
        self.query_body = Some((raw, spec, Vec::new()));
    }

    fn parse_directive_tail(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        if is_delimiter(trimmed, '=', steps) || is_delimiter(trimmed, '*', steps) {
            self.flush_open_blocks(steps);
            self.pending = Pending::None;
            return true;
        }
        if trimmed == "'''" {
            self.flush_open_blocks(steps);
            self.blocks.push(Block::Rule);
            return true;
        }
        if self.parse_attribute_directive(trimmed, steps) {
            return true;
        }
        self.parse_media_directive(trimmed, steps)
    }

    /// A Datalog `[mneme-query, ...]` or AsciiDoc attribute line.
    fn parse_attribute_directive(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        if let Some(parsed) = mneme_doc::datalog::parse_attribute_line(trimmed) {
            self.flush_open_blocks(steps);
            self.pending = Pending::Query {
                raw: trimmed.to_owned(),
                spec: parsed,
            };
            return true;
        }
        let Some(attribute) = parse_attribute_line(trimmed) else {
            return false;
        };
        self.flush_open_blocks(steps);
        self.pending = attribute;
        true
    }

    /// An AsciiDoc image macro, document attribute, or block macro line.
    fn parse_media_directive(&mut self, trimmed: &str, steps: &mut usize) -> bool {
        if let Some((target, pin, caption)) = parse_image_macro(trimmed) {
            self.flush_open_blocks(steps);
            self.pending = Pending::None;
            self.blocks.push(Block::Image {
                target,
                pin,
                caption,
            });
            return true;
        }
        if is_document_attribute(trimmed) || is_block_macro(trimmed) {
            self.flush_open_blocks(steps);
            self.pending = Pending::None;
            return true;
        }
        false
    }

    /// Close the open paragraph and list, keeping their order in `blocks`.
    fn flush_open_blocks(&mut self, steps: &mut usize) {
        flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
        flush_list(&mut self.list, &mut self.blocks);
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
            line: self.line,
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

    fn finish(mut self, steps: &mut usize) -> (Vec<Block>, Vec<FootnoteDefinition>) {
        flush_paragraph(&mut self.paragraph, &mut self.blocks, steps);
        flush_list(&mut self.list, &mut self.blocks);
        self.finish_query_body();
        self.flush_pending_query();
        self.finish_open_blocks(steps);
        (self.blocks, self.footnotes)
    }

    /// Close an unterminated query body at the end of the source.
    fn finish_query_body(&mut self) {
        let Some((raw, spec, lines)) = self.query_body.take() else {
            return;
        };
        let body_text = lines.join("\n");
        let key = format!("{raw}\n----\n{body_text}");
        self.blocks.push(Block::Query {
            key,
            spec,
            body: Some(body_text),
        });
    }

    /// Close every block still open at the end of the source.
    fn finish_open_blocks(&mut self, steps: &mut usize) {
        if let Some((language, lines)) = self.code.take() {
            self.blocks.push(code_block(language, lines, steps));
        }
        if let Some((kind, lines)) = self.math.take() {
            self.blocks.push(math_block(&kind, &lines, steps, true));
        }
        if let Some(lines) = self.quote.take() {
            self.blocks.push(Block::Quote(quote_lines(&lines, steps)));
        }
        if let Some(table) = self.table.take() {
            self.blocks.push(table.into_block(steps));
        }
    }
}

#[cfg(test)]
mod tests;
