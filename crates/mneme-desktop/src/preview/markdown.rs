//! A bounded Markdown reading view over the same blocks as the AsciiDoc one.
//!
//! Recognized: ATX headings; paragraphs with hard breaks (two trailing spaces
//! or a backslash); `-`, `*`, `+` and numbered lists, nested by indentation,
//! with `[ ]`/`[x]` checklist boxes; fenced code; block quotes and Obsidian
//! callouts (`> [!note]`); pipe tables with a separator row; thematic breaks;
//! and an image alone on its line, shown as an unavailable image because a
//! Markdown target is a path, never a pinned source. Front matter and HTML
//! comments are not shown. Inline: `**strong**`, `*emphasis*`, `` `code` ``,
//! `[label](target)`, `[[wiki links]]`, `<autolinks>`, bare URLs and backslash
//! escapes. Nothing is executed or fetched, and raw HTML stays text.

/// The longest run of characters a construct may span on one line; longer
/// candidates stay text, which keeps every line's work proportional to it.
const CONSTRUCT_LIMIT: usize = super::LINK_LABEL_LIMIT;

/// Parse Markdown into raw blocks, retaining definitions for note finalization.
pub(super) fn parse(source: &str) -> super::RawParse {
    // Front matter is hidden only when it closes, as every reader of the note
    // finds it; its lines never reach the fence scanner. Lines end at `\n`,
    // `\r\n` or a bare `\r`, as every reader of the note splits them.
    let header_end = mneme_notes::frontmatter::split(source)
        .0
        .map_or(0, str::len);
    let lines = mneme_notes::lines::of(source);
    let mut reader = Reader::new(lines.clone().count());
    let mut start = 0_usize;
    for (index, line) in lines.enumerate() {
        let is_body = start >= header_end;
        start = start.saturating_add(line.len());
        let line = mneme_notes::lines::without_ending(line);
        reader.steps = reader.steps.saturating_add(line.len());
        if is_body {
            reader.line(index, line);
        }
    }
    reader.finish()
}

/// An open fenced code block.
struct Fence {
    language: Option<String>,
    lines: Vec<String>,
}

/// A list item waiting for its continuation lines.
struct PendingItem {
    depth: usize,
    task: Option<super::Task>,
    text: String,
    /// The zero-based line of the item's marker.
    line: usize,
}

/// Where the reader is between lines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Body,
    Comment,
}

struct Reader {
    blocks: Vec<super::Block>,
    paragraph: Vec<String>,
    list: Option<(super::ListKind, Vec<PendingItem>)>,
    quote: Vec<String>,
    table: Vec<String>,
    fence: Option<Fence>,
    /// The containers and fenced code of the body lines read so far.
    markdown: mneme_notes::fence::Scanner,
    display_math: Option<(String, String)>,
    footnotes: Vec<super::FootnoteDefinition>,
    region: Region,
    steps: usize,
}

impl Reader {
    fn new(line_count: usize) -> Reader {
        Reader {
            blocks: Vec::with_capacity(line_count.min(super::PREVIEW_SOURCE_LIMIT)),
            paragraph: Vec::new(),
            list: None,
            quote: Vec::new(),
            table: Vec::new(),
            fence: None,
            markdown: mneme_notes::fence::Scanner::default(),
            display_math: None,
            footnotes: Vec::new(),
            region: Region::Body,
            steps: 0,
        }
    }

    fn line(&mut self, index: usize, line: &str) {
        let trimmed = line.trim();
        // Inside fenced code the scanner reads every line; a line that ends
        // the fence's container is then read afresh below as what it is.
        let fenced = self.fence.is_some().then(|| {
            let (markdown, kind) = std::mem::take(&mut self.markdown).line(line);
            self.markdown = markdown;
            kind
        });
        if fenced.is_some_and(|kind| self.fenced_line(kind)) || self.hidden_line(trimmed) {
            return;
        }
        if self.display_math.is_some() || trimmed.starts_with("$$") {
            self.math_line(trimmed);
            return;
        }
        let kind = fenced.unwrap_or_else(|| {
            let (markdown, kind) = std::mem::take(&mut self.markdown).line(line);
            self.markdown = markdown;
            kind
        });
        if trimmed.is_empty() {
            self.flush();
            return;
        }
        if let mneme_notes::fence::Line::Open { info, .. } = kind {
            self.flush();
            self.fence = Some(fence_open(info));
            return;
        }
        if let Some((level, text)) = heading(trimmed) {
            self.flush();
            self.blocks.push(super::Block::Heading {
                level,
                text: mneme_notes::linking::blocks::without_marker(text).to_owned(),
            });
            return;
        }
        if is_rule(trimmed) {
            self.flush();
            self.blocks.push(super::Block::Rule);
            return;
        }
        if let Some((label, text)) = footnote_definition(trimmed) {
            self.flush();
            self.footnotes
                .push(super::FootnoteDefinition { label, text });
            return;
        }
        self.content_line(index, line, trimmed);
    }

    fn math_line(&mut self, trimmed: &str) {
        if self.display_math.is_none() {
            self.flush();
            let rest = trimmed.strip_prefix("$$").unwrap_or_default();
            if let Some(close) = rest.find("$$") {
                let body = rest[..close].trim().to_owned();
                let source = trimmed.to_owned();
                self.blocks
                    .push(math_block(source, body, &mut self.steps, None));
            } else {
                self.display_math = Some((trimmed.to_owned(), rest.trim().to_owned()));
            }
            return;
        }
        let Some((source, body)) = self.display_math.as_mut() else {
            return;
        };
        if let Some(close) = trimmed.find("$$") {
            body.push_str(trimmed[..close].trim());
            source.push('\n');
            source.push_str(trimmed);
            if let Some((source, body)) = self.display_math.take() {
                self.blocks
                    .push(math_block(source, body, &mut self.steps, None));
            }
        } else {
            body.push('\n');
            body.push_str(trimmed);
            source.push('\n');
            source.push_str(trimmed);
        }
    }

    /// Collect a line inside fenced code, `kind` as the scanner read it,
    /// without its container prefix or the opening fence's indentation, and
    /// close the block at its own fence or where its container ends. Whether
    /// the line was the block's.
    fn fenced_line(&mut self, kind: mneme_notes::fence::Line<'_>) -> bool {
        let Some(fence) = self.fence.as_mut() else {
            return false;
        };
        if let mneme_notes::fence::Line::Code { padding, text } = kind {
            let mut code = " ".repeat(usize::from(padding));
            code.push_str(text);
            fence.lines.push(code);
            return true;
        }
        if let Some(fence) = self.fence.take() {
            self.blocks.push(fenced_block(fence, &mut self.steps));
        }
        kind == mneme_notes::fence::Line::Close
    }

    /// Skip HTML comments.
    fn hidden_line(&mut self, trimmed: &str) -> bool {
        match self.region {
            Region::Comment => {
                if trimmed.contains("-->") {
                    self.region = Region::Body;
                }
                true
            }
            Region::Body if trimmed.starts_with("<!--") => {
                self.flush_paragraph();
                if !trimmed.contains("-->") {
                    self.region = Region::Comment;
                }
                true
            }
            Region::Body => false,
        }
    }

    /// A quote, table, list, lone image, list continuation or paragraph line.
    fn content_line(&mut self, index: usize, line: &str, trimmed: &str) {
        // A lone `^id` line names the block above it and shows nothing.
        if trimmed.starts_with('^')
            && mneme_notes::linking::blocks::without_marker(trimmed).is_empty()
        {
            return;
        }
        if let Some(quoted) = trimmed.strip_prefix('>') {
            self.flush_except_quote();
            self.quote
                .push(quoted.strip_prefix(' ').unwrap_or(quoted).to_owned());
            return;
        }
        if trimmed.starts_with('|') {
            self.flush_paragraph();
            self.flush_list();
            self.flush_quote();
            self.table.push(trimmed.to_owned());
            return;
        }
        if let Some((kind, depth, text)) = list_item(line) {
            self.list_item(index, line, (kind, depth, text));
            return;
        }
        if let Some(target) = lone_embed(trimmed) {
            self.flush();
            self.blocks.push(super::Block::Embed { target });
            return;
        }
        if let Some((caption, target)) = lone_image(trimmed) {
            self.flush();
            self.blocks.push(super::Block::Image {
                pin: mneme_doc::images::parse_target(target).ok(),
                target: target.to_owned(),
                caption,
            });
            return;
        }
        let is_continuation = line.starts_with(' ') || line.starts_with('\t');
        // Logseq's block id and fold properties belong to the bullet, not its text.
        let is_property = trimmed.starts_with("id::") || trimmed.starts_with("collapsed::");
        if is_continuation && is_property && self.list.is_some() {
            return;
        }
        if is_continuation
            && let Some((_, items)) = self.list.as_mut()
            && let Some(last) = items.last_mut()
        {
            last.text.push(' ');
            last.text
                .push_str(mneme_notes::linking::blocks::without_marker(trimmed));
            return;
        }
        self.flush_list();
        self.flush_quote();
        self.flush_table();
        self.paragraph
            .push(mneme_notes::linking::blocks::without_marker(line.trim_start()).to_owned());
    }

    /// Add one list item. Its box is a checklist task only when the editor's
    /// toggle accepts the line, so every box shown can be ticked.
    fn list_item(&mut self, index: usize, line: &str, item: (super::ListKind, usize, &str)) {
        let (kind, depth, text) = item;
        self.flush_paragraph();
        self.flush_quote();
        self.flush_table();
        let task = mneme_notes::editing::tasks::state(line).map(|is_done| super::Task {
            is_done,
            line: index,
        });
        let text = match (task, super::task_box(text)) {
            (Some(_), Some((_, rest))) => rest,
            _ => text,
        };
        let item = PendingItem {
            depth,
            task,
            text: mneme_notes::linking::blocks::without_marker(text).to_owned(),
            line: index,
        };
        if let Some((current, items)) = self.list.as_mut()
            && *current == kind
        {
            items.push(item);
            return;
        }
        self.flush_list();
        self.list = Some((kind, vec![item]));
    }

    fn flush(&mut self) {
        self.flush_paragraph();
        self.flush_list();
        self.flush_quote();
        self.flush_table();
    }

    fn flush_except_quote(&mut self) {
        self.flush_paragraph();
        self.flush_list();
        self.flush_table();
    }

    fn flush_paragraph(&mut self) {
        let lines = std::mem::take(&mut self.paragraph);
        let spans = joined(&lines, &mut self.steps);
        if !spans.is_empty() {
            self.blocks.push(super::Block::Paragraph(spans));
        }
    }

    fn flush_list(&mut self) {
        let Some((kind, pending)) = self.list.take() else {
            return;
        };
        let mut items = Vec::with_capacity(pending.len());
        for item in pending {
            items.push(super::ListItem {
                depth: item.depth,
                spans: inline(&item.text, &mut self.steps),
                task: item.task,
                line: item.line,
            });
        }
        self.blocks.push(super::Block::List { kind, items });
    }

    fn flush_quote(&mut self) {
        let lines = std::mem::take(&mut self.quote);
        let Some(first) = lines.first() else {
            return;
        };
        if let Some((kind, title)) = callout(first) {
            // The callout title is set apart in bold above the body.
            let body = lines.get(1..).unwrap_or_default();
            let mut spans = Vec::with_capacity(body.len().saturating_add(2));
            if !title.is_empty() {
                spans.push(super::Span::Strong(title.to_owned()));
                if !body.is_empty() {
                    spans.push(super::Span::LineBreak);
                }
            }
            spans.extend(joined(body, &mut self.steps));
            self.blocks.push(super::Block::Admonition { kind, spans });
            return;
        }
        let mut quoted = Vec::with_capacity(lines.len());
        for line in &lines {
            let spans = inline(line, &mut self.steps);
            if !spans.is_empty() {
                quoted.push(spans);
            }
        }
        self.blocks.push(super::Block::Quote(quoted));
    }

    fn flush_table(&mut self) {
        let rows = std::mem::take(&mut self.table);
        if rows.is_empty() {
            return;
        }
        let has_header = rows.get(1).is_some_and(|row| is_separator_row(row));
        if !has_header {
            // A pipe table needs its separator row; anything else is text.
            self.paragraph = rows;
            self.flush_paragraph();
            return;
        }
        let block = table(&rows, &mut self.steps);
        self.blocks.push(block);
    }

    fn finish(mut self) -> super::RawParse {
        self.flush();
        if let Some(fence) = self.fence.take() {
            self.blocks.push(fenced_block(fence, &mut self.steps));
        }
        if let Some((source, _)) = self.display_math.take() {
            self.blocks.push(math_block(
                source,
                String::new(),
                &mut self.steps,
                Some("malformed formula: unclosed display-math delimiter"),
            ));
        }
        super::RawParse {
            blocks: self.blocks,
            steps: self.steps,
            footnotes: self.footnotes,
        }
    }
}

fn math_block(
    source: String,
    body: String,
    steps: &mut usize,
    error: Option<&str>,
) -> super::Block {
    let layout = match error {
        Some(reason) => Err(reason.to_owned()),
        None => {
            let outcome = super::rich::math::layout(&body);
            *steps = steps.saturating_add(outcome.steps);
            outcome.result
        }
    };
    super::Block::Math {
        source,
        layout,
        is_display: true,
    }
}

fn footnote_definition(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("[^")?;
    let (label, text) = rest.split_once("]:")?;
    if label.is_empty()
        || label.len() > 64
        || !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    Some((label.to_owned(), text.trim().to_owned()))
}

/// A code block opened by a fence whose info string is `info`, in the
/// language that string names.
fn fence_open(info: &str) -> Fence {
    let language = info
        .split_whitespace()
        .next()
        .filter(|language| !language.is_empty())
        .map(|language| language.chars().take(32).collect());
    Fence {
        language,
        lines: Vec::new(),
    }
}

/// An ATX heading's level and text: one to six `#`, a space, the text.
fn heading(trimmed: &str) -> Option<(u8, &str)> {
    let level = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    let rest = trimmed.get(level..)?;
    if !(1..=6).contains(&level) || !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim_end();
    Some((u8::try_from(level).ok()?, text))
}

/// A thematic break: three or more `-`, `*` or `_`, optionally spaced.
fn is_rule(trimmed: &str) -> bool {
    let mut marks = trimmed.bytes().filter(|byte| *byte != b' ');
    let Some(first) = marks
        .next()
        .filter(|first| matches!(first, b'-' | b'*' | b'_'))
    else {
        return false;
    };
    let mut count: u32 = 1;
    for mark in marks {
        if mark != first {
            return false;
        }
        count = count.saturating_add(1);
    }
    count >= 3
}

/// A list item's kind, nesting depth and text. Two columns of indentation
/// nest one level, up to six.
fn list_item(line: &str) -> Option<(super::ListKind, usize, &str)> {
    let trimmed = line.trim_start();
    let indent = line.len().saturating_sub(trimmed.len());
    let depth = (indent / 2).saturating_add(1).min(6);
    for marker in ["- ", "* ", "+ "] {
        if let Some(text) = trimmed.strip_prefix(marker) {
            return Some((super::ListKind::Bullets, depth, text.trim_start()));
        }
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let rest = trimmed.get(digits..)?;
    let text = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))?;
    (digits > 0 && digits <= 9).then_some((super::ListKind::Ordered, depth, text.trim_start()))
}

/// A closed or unclosed fenced block: a view when its language is
/// `mneme-view`, code otherwise.
fn fenced_block(fence: Fence, steps: &mut usize) -> super::Block {
    if fence.language.as_deref() == Some(super::queries::VIEW_LANGUAGE) {
        return super::Block::View {
            definition: fence.lines.join("\n"),
        };
    }
    super::code_block(fence.language, fence.lines, steps)
}

/// The target of a line that is exactly one `![[Note]]` or `![[Note#Heading]]`.
fn lone_embed(trimmed: &str) -> Option<String> {
    let inner = trimmed.strip_prefix("![[")?.strip_suffix("]]")?;
    if inner.contains("[[") || inner.contains("]]") {
        return None;
    }
    wiki_target(inner).map(|(target, _)| target)
}

/// The caption and target of a line that is exactly one `![caption](target)`.
/// The caption may escape brackets with a backslash; a target longer than
/// the AsciiDoc image bound is not read.
fn lone_image(trimmed: &str) -> Option<(String, &str)> {
    let inner = trimmed.strip_prefix("![")?.strip_suffix(')')?;
    let (caption, target) = inner.rsplit_once("](")?;
    let target = target.trim();
    if target.is_empty() || target.len() > 128 || target.contains(['(', ')', ' ']) {
        return None;
    }
    let mut unescaped = String::with_capacity(caption.len());
    let mut is_escaped = false;
    for character in caption.chars() {
        if !is_escaped && character == '\\' {
            is_escaped = true;
            continue;
        }
        if !is_escaped && matches!(character, '[' | ']') {
            return None;
        }
        is_escaped = false;
        unescaped.push(character);
    }
    Some((unescaped, target))
}

/// An Obsidian callout header: `[!kind]` and an optional title.
fn callout(first: &str) -> Option<(super::AdmonitionKind, &str)> {
    let rest = first.trim_start().strip_prefix("[!")?;
    let (kind, title) = rest.split_once(']')?;
    let kind = kind.trim_end_matches(['+', '-']).to_ascii_lowercase();
    let kind = match kind.as_str() {
        "tip" | "hint" | "success" | "check" | "done" => super::AdmonitionKind::Tip,
        "important" | "question" | "help" | "faq" => super::AdmonitionKind::Important,
        "warning" | "attention" => super::AdmonitionKind::Warning,
        "caution" | "danger" | "error" | "failure" | "fail" | "missing" | "bug" => {
            super::AdmonitionKind::Caution
        }
        _ => super::AdmonitionKind::Note,
    };
    Some((kind, title.trim()))
}

/// Whether a table row only separates the header: dashes, colons, spaces.
fn is_separator_row(row: &str) -> bool {
    let mut has_dash = false;
    for character in row.chars() {
        match character {
            '-' => has_dash = true,
            '|' | ':' | ' ' => {}
            _ => return false,
        }
    }
    has_dash
}

/// The trimmed cells of a pipe table row.
fn row_cells(row: &str) -> impl Iterator<Item = &str> {
    let inner = row.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').map(str::trim)
}

/// A pipe table whose second row is its separator.
fn table(rows: &[String], steps: &mut usize) -> super::Block {
    let mut cell_count: usize = 0;
    let mut is_truncated = false;
    let mut row_spans = |row: &str, steps: &mut usize| -> Vec<Vec<super::Span>> {
        let mut cells = Vec::with_capacity(super::TABLE_COLUMN_LIMIT.min(row.len()));
        for cell in row_cells(row).take(super::TABLE_COLUMN_LIMIT) {
            if cell_count >= super::TABLE_CELL_LIMIT {
                is_truncated = true;
                break;
            }
            cell_count = cell_count.saturating_add(1);
            cells.push(inline(cell, steps));
        }
        cells
    };
    let header = rows.first().map(|row| row_spans(row, steps));
    let mut body = Vec::with_capacity(rows.len().saturating_sub(2));
    for row in rows.iter().skip(2) {
        let cells = row_spans(row, steps);
        if cells.is_empty() {
            break;
        }
        body.push(cells);
    }
    super::Block::Table {
        header,
        rows: body,
        is_truncated,
    }
}

/// Inline spans of paragraph lines: lines join with a space, and a line
/// ending in two spaces or a backslash ends with a hard break.
fn joined(lines: &[String], steps: &mut usize) -> Vec<super::Span> {
    let mut spans = Vec::with_capacity(lines.len());
    let mut buffer = String::new();
    for line in lines {
        let is_hard_break = line.ends_with("  ") || line.ends_with('\\');
        let text = line.trim_end().trim_end_matches('\\');
        if !buffer.is_empty() {
            buffer.push(' ');
        }
        buffer.push_str(text);
        if is_hard_break {
            spans.extend(inline(&buffer, steps));
            spans.push(super::Span::LineBreak);
            buffer.clear();
        }
    }
    if !buffer.is_empty() {
        spans.extend(inline(&buffer, steps));
    }
    if matches!(spans.last(), Some(super::Span::LineBreak)) {
        spans.pop();
    }
    spans
}

/// Inline Markdown spans of one run of text.
///
/// A delimiter with no closer later in the text is remembered, so a run of
/// unmatched markers is scanned once; every construct is bounded by
/// [`CONSTRUCT_LIMIT`].
fn inline(text: &str, steps: &mut usize) -> Vec<super::Span> {
    // A span is a construct of at least two bytes or the text before one.
    let mut spans = Vec::with_capacity(text.len() / 2 + 1);
    let mut plain = String::new();
    let mut scan = Scan {
        unclosed: std::collections::BTreeSet::new(),
        steps: 0,
    };
    let mut resume_at = 0;
    for (index, character) in text.char_indices() {
        scan.steps = scan.steps.saturating_add(1);
        if index < resume_at {
            continue;
        }
        let rest = &text[index..];
        if let Some(escaped) = rest
            .strip_prefix('\\')
            .and_then(|after| after.chars().next())
            && escaped.is_ascii_punctuation()
        {
            plain.push(escaped);
            resume_at = index.saturating_add(1).saturating_add(escaped.len_utf8());
            continue;
        }
        let is_intraword = rest.starts_with('_')
            && text[..index]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        if !is_intraword && let Some((consumed, span)) = scan.construct(rest) {
            if !plain.is_empty() {
                spans.push(super::Span::Text(std::mem::take(&mut plain)));
            }
            spans.push(span);
            resume_at = index.saturating_add(consumed);
            continue;
        }
        plain.push(character);
    }
    if !plain.is_empty() {
        spans.push(super::Span::Text(plain));
    }
    *steps = steps.saturating_add(scan.steps);
    spans
}

/// The memory of one inline scan: closers known to be absent, and work done.
struct Scan {
    unclosed: std::collections::BTreeSet<&'static str>,
    steps: usize,
}

impl Scan {
    /// The construct at the start of `rest`: bytes consumed and its span.
    fn construct(&mut self, rest: &str) -> Option<(usize, super::Span)> {
        if let Some((consumed, span)) = super::markdown_math(rest, &mut self.steps) {
            return Some((consumed, span));
        }
        if let Some((consumed, span)) = footnote_reference(rest, &mut self.steps) {
            return Some((consumed, span));
        }
        if let Some(inner) = rest.strip_prefix("((")
            && let Some(close) = self.closer(inner, "))")
            && mneme_notes::linking::blocks::is_id(&inner[..close])
        {
            // Logseq's block reference: its label becomes the block's text once
            // the note index resolves it.
            let reference = format!("(({}))", &inner[..close]);
            let span = super::Span::Link {
                label: reference.clone(),
                target: reference,
                wiki: true,
            };
            return Some((close.saturating_add(4), span));
        }
        if let Some(inner) = rest.strip_prefix("[[") {
            let close = self.closer(inner, "]]")?;
            let (target, label) = wiki_target(&inner[..close])?;
            let span = super::Span::Link {
                label,
                target,
                wiki: true,
            };
            return Some((close.saturating_add(4), span));
        }
        if let Some(inner) = rest.strip_prefix('`') {
            let close = self.closer(inner, "`")?;
            let code = &inner[..close];
            return (close > 0)
                .then(|| (close.saturating_add(2), super::Span::Code(code.to_owned())));
        }
        if rest.starts_with('[') || rest.starts_with("![") {
            return self.link(rest);
        }
        if let Some(inner) = rest.strip_prefix('<') {
            return self.autolink(inner);
        }
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', ')']);
            self.steps = self.steps.saturating_add(end);
            return Some((url.len(), url_link(url)));
        }
        self.emphasis(rest)
    }

    /// `[label](target)`, or `![caption](target)` shown as its caption.
    fn link(&mut self, rest: &str) -> Option<(usize, super::Span)> {
        if self.unclosed.contains(")") {
            return None;
        }
        let is_image = rest.starts_with('!');
        let label_start = if is_image { 2 } else { 1 };
        let after = &rest[label_start..];
        let label_end = self.closer(after, "](")?;
        let target_part = &after[label_end.saturating_add(2)..];
        let target_end = self.closer(target_part, ")")?;
        let label = &after[..label_end];
        let target = target_part[..target_end].trim();
        let consumed = label_start
            .saturating_add(label_end)
            .saturating_add(target_end)
            .saturating_add(3);
        let span = if is_image {
            super::Span::Text(format!("[image: {label}]"))
        } else {
            super::Span::Link {
                label: label.to_owned(),
                target: link_target(target),
                wiki: false,
            }
        };
        Some((consumed, span))
    }

    /// `<https://…>`, `<http://…>` or `<mailto:…>`.
    fn autolink(&mut self, inner: &str) -> Option<(usize, super::Span)> {
        let is_url = ["https://", "http://", "mailto:"]
            .iter()
            .any(|scheme| inner.starts_with(scheme));
        if !is_url {
            return None;
        }
        let close = self.closer(inner, ">")?;
        let url = &inner[..close];
        if url.contains(char::is_whitespace) {
            return None;
        }
        Some((close.saturating_add(2), url_link(url)))
    }

    /// `**strong**`, `__strong__`, `*emphasis*` or `_emphasis_`.
    fn emphasis(&mut self, rest: &str) -> Option<(usize, super::Span)> {
        let (marker, is_strong) = [("**", true), ("__", true), ("*", false), ("_", false)]
            .into_iter()
            .find(|(marker, _)| rest.starts_with(marker))?;
        let inner = &rest[marker.len()..];
        if inner.is_empty() || inner.starts_with(' ') {
            return None;
        }
        let close = self.closer(inner, marker)?;
        let text = &inner[..close];
        if close == 0 || text.ends_with(' ') {
            return None;
        }
        let span = if is_strong {
            super::Span::Strong(text.to_owned())
        } else {
            super::Span::Emphasis(text.to_owned())
        };
        Some((close.saturating_add(marker.len().saturating_mul(2)), span))
    }

    /// The offset of `needle` within the construct bound of `inner`,
    /// remembering a needle that does not occur at all.
    fn closer(&mut self, inner: &str, needle: &'static str) -> Option<usize> {
        if self.unclosed.contains(needle) {
            return None;
        }
        match inner.find(needle) {
            Some(found) => {
                self.steps = self.steps.saturating_add(found);
                (found <= CONSTRUCT_LIMIT).then_some(found)
            }
            None => {
                self.steps = self.steps.saturating_add(inner.len());
                self.unclosed.insert(needle);
                None
            }
        }
    }
}

fn footnote_reference(rest: &str, steps: &mut usize) -> Option<(usize, super::Span)> {
    let inner = rest.strip_prefix("[^")?;
    let close = inner.find(']')?;
    *steps = steps.saturating_add(close);
    let label = &inner[..close];
    if label.is_empty()
        || label.len() > 64
        || !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    let consumed = close.saturating_add(3);
    Some((
        consumed,
        super::Span::FootnoteReference {
            label: label.to_owned(),
            source: rest[..consumed].to_owned(),
            body: None,
            number: None,
            reason: None,
        },
    ))
}

/// A link whose label is its URL.
fn url_link(url: &str) -> super::Span {
    super::Span::Link {
        label: url.to_owned(),
        target: url.to_owned(),
        wiki: false,
    }
}

/// The target and label of a wiki link: `target`, `target|label`,
/// `target#heading` or `#heading` in the same note. The heading stays in the
/// target, so opening the link can move to it. Unlike AsciiDoc, a comma is
/// part of the target.
fn wiki_target(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    let (target, label) = raw
        .split_once('|')
        .map_or((raw, raw), |(target, label)| (target.trim(), label.trim()));
    let (note, heading) = target
        .split_once('#')
        .map_or((target, ""), |(note, heading)| {
            (note.trim(), heading.trim())
        });
    if note.is_empty() && heading.is_empty() {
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

/// A Markdown link target as the note index resolves it: a relative target
/// is percent-decoded (`My%20Note.md` names `My Note.md`); a URL is kept.
fn link_target(target: &str) -> String {
    if target.contains("://") || target.starts_with("mailto:") {
        return target.to_owned();
    }
    let bytes = target.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    for _ in 0..bytes.len() {
        let Some(byte) = bytes.get(index).copied() else {
            break;
        };
        let escaped = (byte == b'%')
            .then(|| bytes.get(index.saturating_add(1)..index.saturating_add(3)))
            .flatten()
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match escaped {
            Some(value) => {
                decoded.push(value);
                index = index.saturating_add(3);
            }
            None => {
                decoded.push(byte);
                index = index.saturating_add(1);
            }
        }
    }
    String::from_utf8(decoded).unwrap_or_else(|_| target.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> super::super::Span {
        super::super::Span::Text(value.to_owned())
    }

    #[test]
    fn blocks_cover_headings_lists_tasks_code_quotes_tables_and_rules() {
        let source = "---\ntitle: Hidden\n---\n# Title\n\nFirst line\nsame paragraph  \nafter break\n\n- [ ] open\n  - [x] nested done\n1. one\n\n```rust\nlet x = 1;\n```\n> quoted *line*\n\n> [!warning] Mind\n> the gap\n\n| A | B |\n|---|:-:|\n| 1 | 2 |\n\n***\n![Chart](images/c.png)\n<!-- hidden\nstill hidden -->\n";
        let blocks = parse(source).blocks;
        assert_eq!(
            blocks[0],
            super::super::Block::Heading {
                level: 1,
                text: "Title".to_owned()
            }
        );
        assert_eq!(
            blocks[1],
            super::super::Block::Paragraph(vec![
                text("First line same paragraph"),
                super::super::Span::LineBreak,
                text("after break"),
            ])
        );
        let (kind, items) = if let super::super::Block::List { kind, items } = &blocks[2] {
            Some((kind, items))
        } else {
            None
        }
        .expect("bullets");
        assert_eq!(*kind, super::super::ListKind::Bullets);
        assert_eq!(
            items[0].task,
            Some(super::super::Task {
                is_done: false,
                line: 9
            })
        );
        assert_eq!(
            (items[1].depth, items[1].task.map(|task| task.is_done)),
            (2, Some(true))
        );
        assert!(matches!(
            &blocks[3],
            super::super::Block::List {
                kind: super::super::ListKind::Ordered,
                ..
            }
        ));
        assert!(matches!(
            &blocks[4],
            super::super::Block::Code {
                language: Some(language),
                lines,
                highlighted: Some(tokens),
                highlight_error: None,
            } if language == "rust"
                && lines == &["let x = 1;".to_owned()]
                && tokens.first().is_some_and(|line| {
                    line.iter().any(|token| token.kind == super::super::rich::code::Kind::Keyword)
                })
        ));
        assert_eq!(
            blocks[5],
            super::super::Block::Quote(vec![vec![
                text("quoted "),
                super::super::Span::Emphasis("line".to_owned())
            ]])
        );
        assert_eq!(
            blocks[6],
            super::super::Block::Admonition {
                kind: super::super::AdmonitionKind::Warning,
                spans: vec![
                    super::super::Span::Strong("Mind".to_owned()),
                    super::super::Span::LineBreak,
                    text("the gap")
                ]
            }
        );
        let (header, rows, is_truncated) = if let super::super::Block::Table {
            header,
            rows,
            is_truncated,
        } = &blocks[7]
        {
            Some((header, rows, is_truncated))
        } else {
            None
        }
        .expect("table");
        assert_eq!(header.as_ref().map(Vec::len), Some(2));
        assert_eq!(rows, &vec![vec![vec![text("1")], vec![text("2")]]]);
        assert!(!is_truncated);
        assert_eq!(blocks[8], super::super::Block::Rule);
        assert_eq!(
            blocks[9],
            super::super::Block::Image {
                target: "images/c.png".to_owned(),
                pin: None,
                caption: "Chart".to_owned()
            }
        );
        assert_eq!(blocks.len(), 10, "front matter and comments are hidden");
    }

    #[test]
    fn inline_markup_links_and_escapes() {
        let mut steps = 0;
        let spans = inline(
            "**b** and _e_ in snake_case `c*d` [[Plan|the plan]] [doc](My%20Note.md) <https://x.y> see https://ex.com. \\*lit\\* ![alt](a.png) <b>raw</b>",
            &mut steps,
        );
        assert_eq!(
            spans,
            vec![
                super::super::Span::Strong("b".to_owned()),
                text(" and "),
                super::super::Span::Emphasis("e".to_owned()),
                text(" in snake_case "),
                super::super::Span::Code("c*d".to_owned()),
                text(" "),
                super::super::Span::Link {
                    label: "the plan".to_owned(),
                    target: "Plan".to_owned(),
                    wiki: true
                },
                text(" "),
                super::super::Span::Link {
                    label: "doc".to_owned(),
                    target: "My Note.md".to_owned(),
                    wiki: false
                },
                text(" "),
                url_link("https://x.y"),
                text(" see "),
                url_link("https://ex.com"),
                text(". *lit* "),
                text("[image: alt]"),
                text(" <b>raw</b>"),
            ]
        );
    }

    #[test]
    fn unmatched_markers_scan_linearly() {
        for unit in [
            "*",
            "_",
            "[",
            "`",
            "[[",
            "](",
            "<https://",
            "**a ",
            "[a](",
            "\\",
        ] {
            let source = format!("x{}", unit.repeat(20_000));
            let outcome = parse(&source);
            assert!(
                outcome.steps <= source.len().saturating_mul(8),
                "{unit}: {} steps for {} bytes",
                outcome.steps,
                source.len()
            );
        }
    }

    #[test]
    fn a_lone_image_line_keeps_its_pinned_target_and_escaped_caption() {
        let pin = mneme_doc::SourcePin {
            source: mneme_core::RecordId::from_bytes([1; 16]),
            revision: mneme_core::RevisionId::from_bytes([2; 16]),
        };
        let target = mneme_doc::images::target(pin);
        let blocks = parse(&format!("![Chart \\[1\\]]({target})\n![a]b](x.png)")).blocks;
        assert_eq!(
            blocks[0],
            super::super::Block::Image {
                target,
                pin: Some(pin),
                caption: "Chart [1]".to_owned()
            }
        );
        assert!(
            matches!(&blocks[1], super::super::Block::Paragraph(_)),
            "an unescaped bracket is not a lone image: {:?}",
            blocks[1]
        );
    }

    #[test]
    fn a_lone_embed_line_is_an_embed_and_wiki_links_keep_their_heading() {
        let views =
            parse("```mneme-view\nlayout: table\nfrom: all\n```\n```rust\nlet x = 1;\n```\n")
                .blocks;
        assert_eq!(
            views[0],
            super::super::Block::View {
                definition: "layout: table\nfrom: all".to_owned()
            },
            "a mneme-view fence is a view"
        );
        assert!(
            matches!(&views[1], super::super::Block::Code { .. }),
            "other fences stay code"
        );
        let blocks =
            parse("![[Seeds#Beans]]\n\nSee [[Seeds#Peas|peas]], [[#Top]] and [[Plan]].\n").blocks;
        assert_eq!(
            blocks[0],
            super::super::Block::Embed {
                target: "Seeds#Beans".to_owned()
            }
        );
        let spans = if let super::super::Block::Paragraph(spans) = &blocks[1] {
            Some(spans)
        } else {
            None
        };
        let links: Vec<(String, String)> = spans
            .expect("a paragraph")
            .iter()
            .filter_map(|span| match span {
                super::super::Span::Link { label, target, .. } => {
                    Some((target.clone(), label.clone()))
                }
                super::super::Span::Text(_)
                | super::super::Span::Strong(_)
                | super::super::Span::Emphasis(_)
                | super::super::Span::Code(_)
                | super::super::Span::Math { .. }
                | super::super::Span::FootnoteReference { .. }
                | super::super::Span::LineBreak => None,
            })
            .collect();
        let pair = |target: &str, label: &str| (target.to_owned(), label.to_owned());
        assert_eq!(
            links,
            vec![
                pair("Seeds#Peas", "peas"),
                pair("#Top", "#Top"),
                pair("Plan", "Plan")
            ]
        );
        assert!(
            matches!(
                &parse("![[Plan]] and more\n").blocks[0],
                super::super::Block::Paragraph(_)
            ),
            "an embed shares no line"
        );
    }

    /// The language and lines of each code block `source` renders.
    fn code_blocks(source: &str) -> Vec<(Option<String>, Vec<String>)> {
        parse(source)
            .blocks
            .into_iter()
            .filter_map(|block| {
                if let super::super::Block::Code {
                    language, lines, ..
                } = block
                {
                    Some((language, lines))
                } else {
                    None
                }
            })
            .collect()
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| (*line).to_owned()).collect()
    }

    #[test]
    fn a_run_followed_by_a_no_break_space_keeps_the_fence_open() {
        assert_eq!(
            code_blocks("```\ncode\n```\u{a0}\nstill code\n```\nafter\n"),
            vec![(None, lines(&["code", "```\u{a0}", "still code"]))]
        );
    }

    #[test]
    fn code_lines_lose_the_container_and_up_to_the_opening_indent() {
        assert_eq!(
            code_blocks("  ```text\n  two\n    four\n one\nnone\n  ```\n"),
            vec![(
                Some("text".to_owned()),
                lines(&["two", "  four", "one", "none"])
            )]
        );
        assert_eq!(
            code_blocks("- item\n\n  ```\n  code\n    more\n  ```\n"),
            vec![(None, lines(&["code", "  more"]))]
        );
        assert_eq!(
            code_blocks("> ```rust\n> let x = 1;\n> ```\n"),
            vec![(Some("rust".to_owned()), lines(&["let x = 1;"]))]
        );
        assert_eq!(code_blocks("\t```\ncode\n"), Vec::new());
        assert_eq!(
            code_blocks("  ```\n\tcode\n  ```\n"),
            vec![(None, lines(&["  code"]))],
            "a tab across the removed indent keeps its other columns"
        );
    }

    #[test]
    fn a_line_that_ends_a_fence_container_is_read_afresh() {
        let blocks = parse("> ```\n> code\nafter\n").blocks;
        assert_eq!(
            code_blocks("> ```\n> code\nafter\n"),
            vec![(None, lines(&["code"]))]
        );
        assert!(
            matches!(blocks.last(), Some(super::super::Block::Paragraph(_))),
            "{blocks:?}"
        );
    }

    #[test]
    fn only_front_matter_that_closes_is_hidden() {
        assert_eq!(parse("---\na: b\n---\n").blocks, Vec::new());
        assert_eq!(parse("---\nnotes: |\n  ---\n---\n").blocks, Vec::new());
        assert!(!parse("---\nshown\n").blocks.is_empty());
    }

    #[test]
    fn bare_carriage_returns_end_header_and_body_lines() {
        let heading = super::super::Block::Heading {
            level: 1,
            text: "Real".to_owned(),
        };
        for source in ["---\ra: b\r---\r# Real", "---\r\na: b\r\n---\r\n# Real\r\n"] {
            assert_eq!(parse(source).blocks, vec![heading.clone()], "{source:?}");
        }
        assert_eq!(
            code_blocks("```\rcode\r```\rafter\r"),
            vec![(None, lines(&["code"]))]
        );
    }
}
