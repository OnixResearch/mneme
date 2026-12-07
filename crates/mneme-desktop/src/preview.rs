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
pub mod rich;
pub mod transclusion;
pub mod view;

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

fn code_block(language: Option<String>, lines: Vec<String>, steps: &mut usize) -> Block {
    if language
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case("mermaid"))
    {
        return diagram_block(lines, steps);
    }
    let (highlighted, highlight_error) = match language.as_deref() {
        Some(name) => {
            let work = lines.iter().fold(0usize, |total, line| {
                total.saturating_add(line.len()).saturating_add(1)
            });
            *steps = steps.saturating_add(work);
            match rich::code::highlight(name, &lines) {
                Ok(Some(report)) => (Some(report.lines), None),
                Ok(None) => (None, None),
                Err(reason) => (None, Some(reason.to_owned())),
            }
        }
        None => (None, None),
    };
    Block::Code {
        language,
        lines,
        highlighted,
        highlight_error,
    }
}

fn diagram_block(lines: Vec<String>, steps: &mut usize) -> Block {
    let source = lines.join("\n");
    let outcome = rich::diagram::parse(&source);
    *steps = steps.saturating_add(outcome.steps);
    let drawing = outcome.result.and_then(|model| {
        let layout_steps = match &model {
            rich::diagram::Model::Flowchart { nodes, edges, .. } => {
                nodes.len().saturating_add(edges.len())
            }
            rich::diagram::Model::Sequence {
                participants,
                events,
            } => participants.len().saturating_add(events.len()),
        };
        *steps = steps.saturating_add(layout_steps);
        rich::diagram::layout(&model)
    });
    Block::Diagram { source, drawing }
}

fn math_block(kind: &str, lines: &[String], steps: &mut usize, is_unclosed: bool) -> Block {
    let body = lines.join("\n");
    *steps = steps.saturating_add(body.len());
    let source = format!("[{kind}]\n++++\n{body}\n++++");
    let layout = if is_unclosed {
        Err("malformed formula: unclosed AsciiDoc math block".to_owned())
    } else {
        let outcome = rich::math::layout(&body);
        *steps = steps.saturating_add(outcome.steps);
        outcome.result
    };
    Block::Math {
        source,
        layout,
        is_display: true,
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
    if inner.eq_ignore_ascii_case("stem") || inner.eq_ignore_ascii_case("latexmath") {
        return Some(Pending::Math(inner.to_owned()));
    }
    if inner.eq_ignore_ascii_case("mermaid") {
        return Some(Pending::Source(Some("mermaid".to_owned())));
    }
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
    let initial_steps = *steps;
    let character_count = text.chars().count();
    *steps = steps.saturating_add(character_count);
    let mut characters = Vec::with_capacity(character_count);
    characters.extend(text.chars());
    let mut spans = Vec::with_capacity(characters.len());
    let mut text_run = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        let budget = character_count.saturating_mul(10).saturating_add(1);
        if steps.saturating_sub(initial_steps) > budget {
            text_run.extend(characters[index..].iter());
            *steps = steps.saturating_add(characters.len().saturating_sub(index));
            break;
        }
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
    if let Some(next) = parse_inline_special(characters, index, text_run, spans, steps) {
        return Some(next);
    }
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

fn parse_inline_special(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if characters[index] == '$' {
        return parse_dollar_math(characters, index, text_run, spans, steps);
    }
    let macros = ["footnote:[", "stem:[", "latexmath:["];
    let prefix = macros
        .iter()
        .find(|prefix| starts_with(characters, index, prefix, steps))?;
    parse_asciidoc_macro(AsciidocMacro {
        characters,
        index,
        prefix,
        text_run,
        spans,
        steps,
    })
}

fn parse_dollar_math(
    characters: &[char],
    index: usize,
    text_run: &mut String,
    spans: &mut Vec<Span>,
    steps: &mut usize,
) -> Option<usize> {
    if characters.get(index + 1) == Some(&'$') {
        return None;
    }
    let close = bounded_delimiter(characters, index + 1, '$', rich::math::SOURCE_LIMIT, steps);
    let inner_end = close.unwrap_or(characters.len());
    let raw_end = close.map_or(characters.len(), |end| end + 1);
    let raw: String = characters[index..raw_end].iter().collect();
    let inner: String = characters[index + 1..inner_end].iter().collect();
    flush_text(text_run, spans);
    if let Some(close) = close {
        let outcome = rich::math::layout(&inner);
        *steps = steps.saturating_add(outcome.steps);
        spans.push(Span::Math {
            source: raw,
            layout: outcome.result,
        });
        Some(close + 1)
    } else {
        spans.push(Span::Math {
            source: raw,
            layout: Err("malformed formula: missing closing dollar delimiter".to_owned()),
        });
        Some(characters.len())
    }
}

struct AsciidocMacro<'a> {
    characters: &'a [char],
    index: usize,
    prefix: &'a str,
    text_run: &'a mut String,
    spans: &'a mut Vec<Span>,
    steps: &'a mut usize,
}

fn parse_asciidoc_macro(input: AsciidocMacro<'_>) -> Option<usize> {
    let AsciidocMacro {
        characters,
        index,
        prefix,
        text_run,
        spans,
        steps,
    } = input;
    let body_start = index.saturating_add(prefix.chars().count());
    let Some(close) =
        bounded_delimiter(characters, body_start, ']', rich::math::SOURCE_LIMIT, steps)
    else {
        let raw: String = characters[index..].iter().collect();
        flush_text(text_run, spans);
        if prefix == "footnote:[" {
            spans.push(Span::FootnoteReference {
                label: String::new(),
                source: raw,
                body: None,
                number: None,
                reason: Some("malformed AsciiDoc footnote: missing closing bracket".to_owned()),
            });
        } else {
            spans.push(Span::Math {
                source: raw,
                layout: Err("malformed AsciiDoc formula: missing closing bracket".to_owned()),
            });
        }
        return Some(characters.len());
    };
    if close <= body_start {
        return None;
    }
    let raw: String = characters[index..=close].iter().collect();
    let body: String = characters[body_start..close].iter().collect();
    flush_text(text_run, spans);
    if prefix == "footnote:[" {
        spans.push(Span::FootnoteReference {
            label: String::new(),
            source: raw,
            body: Some(body),
            number: None,
            reason: None,
        });
    } else {
        let outcome = rich::math::layout(&body);
        *steps = steps.saturating_add(outcome.steps);
        spans.push(Span::Math {
            source: raw,
            layout: outcome.result,
        });
    }
    Some(close + 1)
}

fn bounded_delimiter(
    characters: &[char],
    start: usize,
    delimiter: char,
    limit: usize,
    steps: &mut usize,
) -> Option<usize> {
    let end = start.saturating_add(limit).min(characters.len());
    let mut index = start;
    while index < end {
        *steps = steps.saturating_add(1);
        if characters[index] == '\\' {
            index = index.saturating_add(2);
            continue;
        }
        if characters[index] == delimiter {
            return Some(index);
        }
        index = index.saturating_add(1);
    }
    None
}

pub(super) fn markdown_math(rest: &str, steps: &mut usize) -> Option<(usize, Span)> {
    if !rest.starts_with('$') || rest.starts_with("$$") {
        return None;
    }
    let mut close = None;
    let mut is_escaped = false;
    for (index, character) in rest.char_indices().skip(1) {
        *steps = steps.saturating_add(1);
        if index > rich::math::SOURCE_LIMIT {
            break;
        }
        if !is_escaped && character == '$' {
            close = Some(index);
            break;
        }
        is_escaped = character == '\\' && !is_escaped;
    }
    let (consumed, source, inner, error) = match close {
        Some(end) => (end + 1, rest[..=end].to_owned(), &rest[1..end], None),
        None => (
            rest.len(),
            rest.to_owned(),
            &rest[1..],
            Some("malformed formula: missing closing dollar delimiter"),
        ),
    };
    let layout = match error {
        Some(reason) => Err(reason.to_owned()),
        None => {
            let outcome = rich::math::layout(inner);
            *steps = steps.saturating_add(outcome.steps);
            outcome.result
        }
    };
    Some((consumed, Span::Math { source, layout }))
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
            Block::Code {
                language, lines, ..
            } => {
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
    fn markdown_footnote_definitions_are_hidden_from_rendered_source_parts() {
        let rendered = parse_parts(
            mneme_notes::Format::Markdown,
            "Read [^one].\n\n[^one]: A retained note.\n",
        );
        assert!(
            rendered
                .parts
                .iter()
                .any(|part| part.lines == (2..3) && part.is_hidden)
        );
        assert!(matches!(
            rendered.blocks.last(),
            Some(Block::Footnotes { entries }) if entries.len() == 1 && entries[0].text == "A retained note."
        ));
    }

    #[test]
    fn bare_carriage_returns_end_the_lines_of_rendered_parts() {
        let rendered = parse_parts(mneme_notes::Format::Markdown, "---\ra: b\r---\r# Real");
        let lines: Vec<std::ops::Range<usize>> = rendered
            .parts
            .iter()
            .map(|part| part.lines.clone())
            .collect();
        assert_eq!(lines, vec![0..3, 3..4]);
        let heading = rendered.parts.get(1).map(|part| part.blocks.clone());
        assert_eq!(
            heading.and_then(|blocks| rendered.blocks.get(blocks).map(<[Block]>::to_vec)),
            Some(vec![Block::Heading {
                level: 1,
                text: "Real".to_owned()
            }])
        );
    }

    #[test]
    fn unclosed_asciidoc_math_and_footnotes_keep_source_and_reason() {
        let math = parse_inline("stem:[x + 1");
        assert!(math.iter().any(|span| matches!(
            span,
            Span::Math { source, layout: Err(reason) }
                if source == "stem:[x + 1" && reason.contains("closing bracket")
        )));
        let footnote = parse_inline("footnote:[missing");
        assert!(footnote.iter().any(|span| matches!(
            span,
            Span::FootnoteReference { source, reason: Some(reason), .. }
                if source == "footnote:[missing" && reason.contains("closing bracket")
        )));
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
                Span::Math { source, .. } | Span::FootnoteReference { source, .. } => {
                    source.clone()
                }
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

    #[test]
    fn asciidoc_query_blocks_parse_standing_inline_and_invalid() {
        let source = "= MOC\n\n[mneme-query, relation=proposed_links, limit=25]\n\n[mneme-query, relation=shared, layout=list]\n----\nshared(A, B) :- relation(:links_repo, A, T), relation(:links_repo, B, T), A != B.\n----\n\n[mneme-query, bogus=1]\n\nAfter.\n";
        let blocks = parse(source);
        assert!(matches!(
            &blocks[1],
            Block::Query { spec: Ok(spec), body: None, .. }
                if spec.relation.as_deref() == Some("proposed_links") && spec.limit == 25
        ));
        assert!(matches!(
            &blocks[2],
            Block::Query { spec: Ok(spec), body: Some(body), .. }
                if spec.relation.as_deref() == Some("shared")
                    && spec.layout == mneme_doc::datalog::QueryLayout::List
                    && body.contains("shared(A, B)")
        ));
        assert!(matches!(
            &blocks[3],
            Block::Query {
                spec: Err(_),
                body: None,
                ..
            }
        ));
        assert!(matches!(&blocks[4], Block::Paragraph(_)));
    }
}
