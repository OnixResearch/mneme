//! Block identities named in a note's own text, and references to them.
//!
//! A block keeps its name in the note, so the name survives other tools
//! editing the file. In Markdown the name is a trailing `^id` marker, as
//! Obsidian writes it, or a Logseq `id::` property line under a bullet; in
//! AsciiDoc it is a `[#id]` block attribute line or an inline `[[id]]` anchor
//! that starts the block's text. [`markers`] reads a note's ids with the lines
//! of the block each names, [`references`] reads the `[[Note#^id]]`,
//! `![[Note#^id]]` and `((id))` references a note makes, and [`name`] adds an
//! id to the block holding a line when the reader copies a link to it.

/// Bytes one id holds at most.
pub const ID_BYTES: usize = 64;
/// Ids one note is read for at most.
pub const MARKER_LIMIT: usize = 10_000;
/// Block references one note is read for at most.
pub const REFERENCE_LIMIT: usize = 10_000;

/// One block id and the block it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    /// The id as written.
    pub id: String,
    /// The zero-based source lines of the block: a paragraph, a heading, a
    /// list item with its children, or what a lone `^id` line follows.
    pub lines: std::ops::Range<usize>,
}

/// The block ids of one note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Markers {
    /// Each id's first occurrence, in source order.
    pub found: Vec<Marker>,
    /// Later occurrences of an id already found, with the zero-based line
    /// that repeats it. Only the first occurrence names a block.
    pub duplicates: Vec<(String, usize)>,
}

impl Markers {
    /// The block `id` names; ids compare without regard to ASCII case.
    pub fn find(&self, id: &str) -> Option<&Marker> {
        self.found
            .iter()
            .find(|marker| marker.id.eq_ignore_ascii_case(id))
    }
}

/// How a note refers to a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceKind {
    /// `[[Note#^id]]`, or `[[#^id]]` for a block of the same note.
    Link,
    /// `![[Note#^id]]`.
    Embed,
    /// Logseq's `((id))`, which names no note.
    Uuid,
}

/// One reference a note makes to a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    /// The note part of `[[Note#^id]]`; empty for `[[#^id]]`, which names the
    /// referring note, and for `((id))`, which may name any note.
    pub note: String,
    pub id: String,
    pub kind: ReferenceKind,
    /// The reference as written inside its brackets, without an alias.
    pub text: String,
}

/// Where a block reference leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The block: its note and source lines at the indexed revision.
    Block {
        document: mneme_core::RecordId,
        lines: std::ops::Range<usize>,
    },
    /// The note part named no note, or more than one.
    Note(crate::linking::LinkProblem),
    /// The note holds no block with the id.
    Missing,
    /// More than one note holds the id of a `((id))` reference.
    Ambiguous,
}

impl Found {
    /// Why the reference leads to no block, in words, or `None` when it
    /// leads to one.
    pub fn problem(&self, reference: &Reference) -> Option<String> {
        match self {
            Found::Block { .. } => None,
            Found::Note(crate::linking::LinkProblem::Unresolved) => {
                Some(format!("no note is named \"{}\"", reference.note))
            }
            Found::Note(crate::linking::LinkProblem::Ambiguous) => Some(format!(
                "more than one note is named \"{}\"",
                reference.note
            )),
            Found::Missing => Some(match reference.kind {
                ReferenceKind::Uuid => format!("no note holds ^{}", reference.id),
                ReferenceKind::Link | ReferenceKind::Embed => {
                    format!("no block ^{} in that note", reference.id)
                }
            }),
            Found::Ambiguous => Some(format!("more than one note holds ^{}", reference.id)),
        }
    }
}

/// One reference of a note and where it leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub reference: Reference,
    pub found: Found,
}

/// The id of the block holding a line, and the source with that id added
/// when the block had none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    /// The source with the new id; `None` when the block already had one.
    pub source: Option<String>,
    /// The zero-based line a new `[#id]` line was inserted at, which moves the
    /// lines from there on down by one.
    pub inserted_line: Option<usize>,
}

/// Where a new id goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placement {
    /// ` ^id` at the end of the line.
    LineEnd(usize),
    /// A `[#id]` line above the line.
    Above(usize),
    /// `[[id]]` where the text of the AsciiDoc list item on the line starts:
    /// after its marker, or before its description list term.
    AfterMarker(usize),
}

/// Whether `text` is a block id: one to [`ID_BYTES`] ASCII letters, digits
/// and dashes.
pub fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= ID_BYTES
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The block ids of a source in `format`.
pub fn markers(source: &str, format: crate::Format) -> Markers {
    let lines: Vec<&str> = source.split('\n').collect();
    let named = match format {
        crate::Format::Markdown => markdown_ids(&lines),
        crate::Format::AsciiDoc => asciidoc_ids(&lines),
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut markers = Markers::default();
    for (id, line, lines) in named {
        if !seen.insert(id.to_ascii_lowercase()) {
            if markers.duplicates.len() < MARKER_LIMIT {
                markers.duplicates.push((id, line));
            }
        } else if markers.found.len() < MARKER_LIMIT {
            markers.found.push(Marker { id, lines });
        }
    }
    markers
}

/// A Markdown line's text without its trailing ` ^id` block marker; a line
/// that is only a marker has no text.
pub fn without_marker(text: &str) -> &str {
    let Some((id, is_alone)) = trailing_marker(text) else {
        return text;
    };
    if is_alone {
        return "";
    }
    let trimmed = text.trim_end();
    trimmed
        .get(..trimmed.len().saturating_sub(id.len().saturating_add(1)))
        .unwrap_or(trimmed)
        .trim_end()
}

/// The block references a source in `format` makes, in source order.
pub fn references(source: &str, format: crate::Format) -> Vec<Reference> {
    let spans = super::link_spans(source, format);
    let mut found = Vec::with_capacity(spans.len().min(REFERENCE_LIMIT));
    for span in spans {
        let Some(raw) = source.get(span.clone()) else {
            continue;
        };
        let target = raw.split('|').next().unwrap_or(raw).trim();
        let Some(reference) =
            parse_target(target).filter(|reference| !reference.text.starts_with("(("))
        else {
            continue;
        };
        let is_embed = span
            .start
            .checked_sub(3)
            .and_then(|start| source.get(start..span.start))
            == Some("![[");
        found.push(Reference {
            kind: if is_embed {
                ReferenceKind::Embed
            } else {
                ReferenceKind::Link
            },
            ..reference
        });
        if found.len() >= REFERENCE_LIMIT {
            return found;
        }
    }
    // `((term))` is an index term in AsciiDoc, so only Markdown has these.
    if format == crate::Format::Markdown {
        let room = REFERENCE_LIMIT.saturating_sub(found.len());
        found.extend(uuid_references(source).into_iter().take(room));
    }
    found
}

/// The block reference a link target names: `Note#^id`, `#^id` for the
/// referring note, or `((id))`; `None` for any other target, such as a note
/// or a `Note#Heading`.
pub fn parse_target(target: &str) -> Option<Reference> {
    let target = target.trim();
    if let Some(id) = target
        .strip_prefix("((")
        .and_then(|rest| rest.strip_suffix("))"))
    {
        return is_id(id).then(|| Reference {
            note: String::new(),
            id: id.to_owned(),
            kind: ReferenceKind::Uuid,
            text: target.to_owned(),
        });
    }
    let (note, fragment) = target.split_once('#')?;
    let id = fragment.trim().strip_prefix('^').filter(|id| is_id(id))?;
    Some(Reference {
        note: note.trim().to_owned(),
        id: id.to_owned(),
        kind: ReferenceKind::Link,
        text: target.to_owned(),
    })
}

/// An AsciiDoc line without the inline `[[id]]` anchor that starts its text,
/// for showing the text the anchor names.
pub fn without_anchor(line: &str) -> std::borrow::Cow<'_, str> {
    let Some(inner) = inline_anchor(line) else {
        return std::borrow::Cow::Borrowed(line);
    };
    let start = inner.start.saturating_sub(2);
    let end = inner.end.saturating_add(2);
    match (line.get(..start), line.get(end..)) {
        (Some(before), Some(after)) => std::borrow::Cow::Owned(format!("{before}{after}")),
        (None, _) | (_, None) => std::borrow::Cow::Borrowed(line),
    }
}

/// The id of the block holding zero-based `line`, giving the block the id
/// `fresh` when it has none: in Markdown a ` ^fresh` marker at the end of the
/// item, heading or paragraph; in AsciiDoc a `[#fresh]` line above a
/// paragraph or section, or `[[fresh]]` at the start of a list item's text.
/// `None` when the line is blank, code or front matter, or when `fresh` is
/// not an id or already names a block of the note.
#[allow(unknown_lints, usize_in_public_api)] // line indexes mirror the editor's line positions
pub fn name(source: &str, format: crate::Format, line: usize, fresh: &str) -> Option<Named> {
    let lines: Vec<&str> = source.split('\n').collect();
    if crate::editing::outline::is_blank(lines.get(line)?) {
        return None;
    }
    let (block, placement) = match format {
        crate::Format::Markdown => markdown_target(&lines, line)?,
        crate::Format::AsciiDoc => asciidoc_target(&lines, line)?,
    };
    let known = markers(source, format);
    if let Some(existing) = known.found.iter().find(|marker| marker.lines == block) {
        return Some(Named {
            id: existing.id.clone(),
            source: None,
            inserted_line: None,
        });
    }
    if !is_id(fresh) || known.find(fresh).is_some() {
        return None;
    }
    let (rebuilt, inserted_line) = placed(&lines, placement, fresh);
    Some(Named {
        id: fresh.to_owned(),
        source: Some(rebuilt),
        inserted_line,
    })
}

/// The inner range of an AsciiDoc inline anchor `[[id]]` that starts a
/// line's text, after any list marker, and runs straight into the text.
/// Such an anchor names the block; it is not a wiki link.
pub(crate) fn inline_anchor(line: &str) -> Option<std::ops::Range<usize>> {
    let start = item_text(line);
    let inner = line.get(start..)?.strip_prefix("[[")?;
    let close = inner.find("]]")?;
    let id = inner.get(..close)?;
    let next = inner.get(close.saturating_add(2)..)?.chars().next()?;
    let open = start.saturating_add(2);
    (is_id(id) && !next.is_whitespace()).then(|| open..open.saturating_add(close))
}

/// The byte where the text of an AsciiDoc line starts: after its
/// indentation and, on a list item, after its `*`, `.` or `-` marker or its
/// `1.` number and the space after it. A description list term, such as
/// `term:: text`, starts the text of its line. Every marker is ASCII, so the
/// byte is a character boundary.
fn item_text(line: &str) -> usize {
    let trimmed = line.trim_start();
    let indent = line.len().saturating_sub(trimmed.len());
    let bytes = trimmed.as_bytes();
    let markers = bytes
        .iter()
        .take_while(|byte| matches!(byte, b'*' | b'.' | b'-'))
        .count();
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let marker = if markers > 0 && bytes.get(markers) == Some(&b' ') {
        markers.saturating_add(1)
    } else if digits > 0
        && trimmed
            .get(digits..)
            .is_some_and(|rest| rest.starts_with(". "))
    {
        digits.saturating_add(2)
    } else {
        0
    };
    indent.saturating_add(marker)
}

/// A Markdown line's trailing block id and whether the line holds nothing
/// else.
fn trailing_marker(text: &str) -> Option<(&str, bool)> {
    let trimmed = text.trim_end();
    let caret = trimmed.rfind('^')?;
    let id = trimmed.get(caret.saturating_add(1)..)?;
    let before = trimmed.get(..caret)?;
    let is_alone = before.trim().is_empty();
    let is_separated = is_alone || before.ends_with([' ', '\t']);
    (is_separated && is_id(id)).then_some((id, is_alone))
}

/// The value of a Logseq `id::` property line.
fn logseq_id(text: &str) -> Option<&str> {
    let value = text.trim().strip_prefix("id::")?.trim();
    is_id(value).then_some(value)
}

/// Every Markdown id with the line it is on and the lines of its block.
fn markdown_ids(lines: &[&str]) -> Vec<(String, usize, std::ops::Range<usize>)> {
    let code = crate::editing::outline::lists::code_lines(lines);
    // A list item's marker line that opens a fence is an item, but the rest
    // of it is the fence's info string, which names no block.
    let prose = crate::editing::outline::lists::prose_lines(lines);
    let mut found = Vec::with_capacity(lines.len().min(MARKER_LIMIT));
    for (index, text) in lines.iter().enumerate() {
        if !prose.get(index).copied().unwrap_or(false) {
            continue;
        }
        let block = match (trailing_marker(text), logseq_id(text)) {
            (Some((id, true)), _) => preceding_block(lines, &code, index).map(|block| (id, block)),
            (Some((id, false)), _) => markdown_block(lines, &code, index).map(|block| (id, block)),
            (None, Some(id)) => crate::editing::outline::lists::innermost(lines, &code, index)
                .filter(|item| item.line < index)
                .map(|item| (id, item.lines)),
            (None, None) => None,
        };
        if let Some((id, block)) = block {
            found.push((id.to_owned(), index, block));
        }
        if found.len() > MARKER_LIMIT.saturating_mul(2) {
            break;
        }
    }
    found
}

/// The Markdown block holding line `index`: its innermost list item, the
/// heading, or the paragraph.
fn markdown_block(lines: &[&str], code: &[bool], index: usize) -> Option<std::ops::Range<usize>> {
    if let Some(item) = crate::editing::outline::lists::innermost(lines, code, index) {
        return Some(item.lines);
    }
    let text = lines.get(index)?;
    if crate::editing::outline::is_markdown_heading(text) {
        return Some(index..index.saturating_add(1));
    }
    Some(paragraph(lines, code, index))
}

/// The run of paragraph lines holding line `index`.
fn paragraph(lines: &[&str], code: &[bool], index: usize) -> std::ops::Range<usize> {
    let is_text = |line: usize| {
        !code.get(line).copied().unwrap_or(true)
            && lines.get(line).is_some_and(|text| {
                !crate::editing::outline::is_blank(text)
                    && !crate::editing::outline::is_markdown_heading(text)
                    && !crate::editing::outline::is_markdown_list_item(text)
                    && trailing_marker(text).is_none_or(|(_, is_alone)| !is_alone)
            })
    };
    let mut start = index;
    while start > 0 && is_text(start.saturating_sub(1)) {
        start = start.saturating_sub(1);
    }
    let mut end = index.saturating_add(1);
    while is_text(end) {
        end = end.saturating_add(1);
    }
    start..end
}

/// The block a lone `^id` line at `index` follows: the run of lines, or the
/// fenced code, just above it.
fn preceding_block(lines: &[&str], code: &[bool], index: usize) -> Option<std::ops::Range<usize>> {
    let end = (0..index).rev().find(|line| {
        !lines
            .get(*line)
            .is_none_or(|text| crate::editing::outline::is_blank(text))
    })?;
    let is_code = |line: usize| code.get(line).copied().unwrap_or(false);
    let belongs = |line: usize| {
        if is_code(end) {
            is_code(line)
        } else {
            !is_code(line)
                && lines.get(line).is_some_and(|text| {
                    !crate::editing::outline::is_blank(text)
                        && !crate::editing::outline::is_markdown_heading(text)
                })
        }
    };
    let mut start = end;
    while start > 0 && belongs(start.saturating_sub(1)) {
        start = start.saturating_sub(1);
    }
    Some(start..end.saturating_add(1))
}

/// Which AsciiDoc lines are text rather than listing, literal or comment
/// blocks.
fn asciidoc_text_lines(lines: &[&str]) -> Vec<bool> {
    let mut blocks = super::prose::Blocks::new(crate::Format::AsciiDoc);
    let mut text_lines = Vec::with_capacity(lines.len());
    for text in lines {
        let (next, is_text) = blocks.reads_text(text);
        blocks = next;
        text_lines.push(is_text);
    }
    text_lines
}

/// Every AsciiDoc id with the line it is on and the lines of its block.
fn asciidoc_ids(lines: &[&str]) -> Vec<(String, usize, std::ops::Range<usize>)> {
    let text_lines = asciidoc_text_lines(lines);
    let mut found = Vec::with_capacity(lines.len().min(MARKER_LIMIT));
    for (index, text) in lines.iter().enumerate() {
        if !text_lines.get(index).copied().unwrap_or(false) {
            continue;
        }
        if let Some(id) = attribute_id(text) {
            if let Some(block) = asciidoc_block_after(lines, index) {
                found.push((id.to_owned(), index, block));
            }
        } else if let Some(id) = inline_anchor(text).and_then(|range| text.get(range)) {
            found.push((id.to_owned(), index, asciidoc_block_at(lines, index)));
        }
        if found.len() > MARKER_LIMIT.saturating_mul(2) {
            break;
        }
    }
    found
}

/// The id of a `[#id]` block attribute line, which may carry roles and
/// options after the id.
fn attribute_id(text: &str) -> Option<&str> {
    let inner = text.trim().strip_prefix("[#")?.strip_suffix(']')?;
    let id = inner.split(['.', '%', ',']).next()?;
    is_id(id).then_some(id)
}

/// The block that the lead lines from `index` on precede.
fn asciidoc_block_after(lines: &[&str], index: usize) -> Option<std::ops::Range<usize>> {
    let (start, text) = lines
        .iter()
        .enumerate()
        .skip(index.saturating_add(1))
        .find(|(_, text)| {
            !crate::editing::outline::is_blank(text)
                && !crate::editing::outline::is_asciidoc_lead(text)
        })?;
    if crate::editing::outline::is_asciidoc_title(text) {
        return Some(start..start.saturating_add(1));
    }
    Some(asciidoc_block_at(lines, start))
}

/// The AsciiDoc block starting at `start`: a list item with its continuation
/// lines, or a paragraph.
fn asciidoc_block_at(lines: &[&str], start: usize) -> std::ops::Range<usize> {
    let is_item = lines
        .get(start)
        .is_some_and(|text| crate::editing::outline::is_asciidoc_list_item(text));
    let end = lines
        .iter()
        .enumerate()
        .skip(start.saturating_add(1))
        .find(|(_, text)| {
            crate::editing::outline::is_blank(text)
                || (is_item && crate::editing::outline::is_asciidoc_list_item(text))
        })
        .map_or(lines.len(), |(index, _)| index);
    start..end
}

/// The Markdown block holding `line` and where its new id goes.
fn markdown_target(lines: &[&str], line: usize) -> Option<(std::ops::Range<usize>, Placement)> {
    let code = crate::editing::outline::lists::code_lines(lines);
    if code.get(line).copied().unwrap_or(true) {
        return None;
    }
    if let Some(item) = crate::editing::outline::lists::innermost(lines, &code, line) {
        // An id at the end of a marker line that opens a fence would be the
        // fence's info string, not a marker.
        let prose = crate::editing::outline::lists::prose_lines(lines);
        return prose
            .get(item.line)
            .copied()
            .unwrap_or(false)
            .then_some((item.lines, Placement::LineEnd(item.line)));
    }
    let text = lines.get(line)?;
    if trailing_marker(text).is_some_and(|(_, is_alone)| is_alone) {
        return None;
    }
    if crate::editing::outline::is_markdown_heading(text) {
        return Some((line..line.saturating_add(1), Placement::LineEnd(line)));
    }
    let block = paragraph(lines, &code, line);
    let last = block.end.saturating_sub(1);
    Some((block, Placement::LineEnd(last)))
}

/// The AsciiDoc block holding `line` and where its new id goes.
fn asciidoc_target(lines: &[&str], line: usize) -> Option<(std::ops::Range<usize>, Placement)> {
    if !asciidoc_text_lines(lines)
        .get(line)
        .copied()
        .unwrap_or(false)
    {
        return None;
    }
    let text = lines.get(line)?;
    if crate::editing::outline::is_asciidoc_lead(text) {
        let block = asciidoc_block_after(lines, line)?;
        return Some((block.clone(), Placement::Above(block.start)));
    }
    if crate::editing::outline::is_asciidoc_title(text) {
        return Some((line..line.saturating_add(1), Placement::Above(line)));
    }
    if crate::editing::outline::is_asciidoc_list_item(text) {
        return Some((asciidoc_block_at(lines, line), Placement::AfterMarker(line)));
    }
    // A continuation line belongs to the item or paragraph above it.
    let mut start = line;
    while start > 0 {
        let above = lines
            .get(start.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        if crate::editing::outline::is_blank(above)
            || crate::editing::outline::is_asciidoc_lead(above)
        {
            break;
        }
        start = start.saturating_sub(1);
        if crate::editing::outline::is_asciidoc_list_item(above) {
            return Some((
                asciidoc_block_at(lines, start),
                Placement::AfterMarker(start),
            ));
        }
    }
    Some((asciidoc_block_at(lines, start), Placement::Above(start)))
}

/// `lines` with `id` placed, and the line a new line was inserted at.
fn placed(lines: &[&str], placement: Placement, id: &str) -> (String, Option<usize>) {
    let mut rebuilt: Vec<String> = lines.iter().map(|text| (*text).to_owned()).collect();
    let inserted = match placement {
        Placement::LineEnd(line) => {
            if let Some(text) = rebuilt.get_mut(line) {
                let kept = text.trim_end().len();
                text.truncate(kept);
                text.push_str(" ^");
                text.push_str(id);
            }
            None
        }
        Placement::Above(line) => {
            let indent: String = lines
                .get(line)
                .map(|text| {
                    text.chars()
                        .take_while(|character| character.is_whitespace())
                        .collect()
                })
                .unwrap_or_default();
            rebuilt.insert(line.min(rebuilt.len()), format!("{indent}[#{id}]"));
            Some(line)
        }
        Placement::AfterMarker(line) => {
            if let Some(text) = rebuilt.get_mut(line) {
                let at = item_text(text).min(text.len());
                text.insert_str(at, &format!("[[{id}]]"));
            }
            None
        }
    };
    (rebuilt.join("\n"), inserted)
}

/// The `((id))` references of a Markdown source outside front matter,
/// fenced code, fence info strings and inline code, which is found across
/// the lines of a paragraph as links find it.
fn uuid_references(source: &str) -> Vec<Reference> {
    let mut found = Vec::with_capacity(source.matches("((").count().min(REFERENCE_LIMIT));
    for stretch in super::prose::stretches(source, crate::Format::Markdown) {
        if stretch.role != super::prose::Role::Text || !stretch.text.contains("((") {
            continue;
        }
        let mut code = super::prose::CodeSpans::of(&stretch);
        let mut start = 0_usize;
        for line in crate::lines::of(stretch.text) {
            let content = crate::lines::without_ending(line);
            let mut search = 0_usize;
            while let Some(at) = content
                .get(search..)
                .and_then(|rest| rest.find("(("))
                .map(|offset| search.saturating_add(offset))
            {
                if found.len() >= REFERENCE_LIMIT {
                    return found;
                }
                let (next, span) = code.at(start.saturating_add(at));
                code = next;
                if let Some(span) = span {
                    search = span.end.saturating_sub(start);
                    continue;
                }
                let inner = content.get(at.saturating_add(2)..).unwrap_or_default();
                let Some(close) = inner.find("))") else {
                    break;
                };
                let id = inner.get(..close).unwrap_or_default();
                if is_id(id) {
                    found.push(Reference {
                        note: String::new(),
                        id: id.to_owned(),
                        kind: ReferenceKind::Uuid,
                        text: format!("(({id}))"),
                    });
                }
                search = at.saturating_add(close).saturating_add(4);
            }
            start = start.saturating_add(line.len());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(source: &str, format: crate::Format) -> Vec<(String, std::ops::Range<usize>)> {
        markers(source, format)
            .found
            .into_iter()
            .map(|marker| (marker.id, marker.lines))
            .collect()
    }

    #[test]
    fn markdown_ids_name_paragraphs_items_headings_and_logseq_bullets() {
        let source = "# Garden ^top\n\nBeans need sun.\nWater daily. ^beans\n\n- Beds ^beds\n  - Tomatoes\n- Shed\n  id:: 64f1c2aa-0b3c-4d5e-9f10-1a2b3c4d5e6f\n  - Tools\n\n| a |\n| - |\n\n^table\n";
        assert_eq!(
            named(source, crate::Format::Markdown),
            vec![
                ("top".to_owned(), 0..1),
                ("beans".to_owned(), 2..4),
                ("beds".to_owned(), 5..7),
                ("64f1c2aa-0b3c-4d5e-9f10-1a2b3c4d5e6f".to_owned(), 7..10),
                ("table".to_owned(), 11..13),
            ]
        );
    }

    #[test]
    fn duplicates_keep_the_first_and_malformed_or_coded_markers_are_text() {
        let source = "One ^dup\n\nTwo ^DUP\n\nThree ^has_underscore\n\nx^2 and 2 ^3x!\n\n```\ncode ^in-code\n```\n";
        let found = markers(source, crate::Format::Markdown);
        assert_eq!(
            found.found,
            vec![Marker {
                id: "dup".to_owned(),
                lines: 0..1
            }]
        );
        assert_eq!(found.duplicates, vec![("DUP".to_owned(), 2)]);
        assert!(!is_id(&"a".repeat(ID_BYTES + 1)));
        assert_eq!(without_marker("Water daily. ^beans"), "Water daily.");
        assert_eq!(without_marker("^alone"), "");
        assert_eq!(without_marker("x^2"), "x^2");
    }

    #[test]
    fn asciidoc_ids_come_from_attribute_lines_and_leading_anchors() {
        let source = "= Title\n\n[#intro]\nFirst paragraph\ngoes on.\n\n[[second]]Second paragraph.\n\n* [[item-1]]Item one\n* Item two\n\n[[Not An Anchor]] stays a link.\n\n----\n[#in-listing]\n----\n";
        assert_eq!(
            named(source, crate::Format::AsciiDoc),
            vec![
                ("intro".to_owned(), 3..5),
                ("second".to_owned(), 6..7),
                ("item-1".to_owned(), 8..9),
            ]
        );
        let links = crate::linking::wiki_links(source, crate::Format::AsciiDoc);
        let targets: Vec<&str> = links.iter().map(|link| link.target.as_str()).collect();
        assert_eq!(targets, vec!["Not An Anchor"], "anchors are not links");
    }

    #[test]
    fn references_read_links_embeds_and_uuids_outside_code() {
        let source = "See [[Garden#^beans|beans]] and ![[Garden#^beds]].\nHere [[#^top]] and ((64f1c2aa)).\n`((not-this))` [[Garden#Heading]]\n```\n((nor-this))\n```\n";
        let found = references(source, crate::Format::Markdown);
        let summary: Vec<(&str, &str, ReferenceKind)> = found
            .iter()
            .map(|reference| {
                (
                    reference.note.as_str(),
                    reference.id.as_str(),
                    reference.kind,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Garden", "beans", ReferenceKind::Link),
                ("Garden", "beds", ReferenceKind::Embed),
                ("", "top", ReferenceKind::Link),
                ("", "64f1c2aa", ReferenceKind::Uuid),
            ]
        );
        assert!(references("((index term))", crate::Format::AsciiDoc).is_empty());
    }

    #[test]
    fn naming_adds_one_marker_only_where_none_names_the_block() {
        let source = "Beans need sun.\nWater daily.\n\n- Beds\n  - Tomatoes ^tom\n";
        let named = name(source, crate::Format::Markdown, 0, "abc123").expect("paragraph");
        assert_eq!(named.id, "abc123");
        assert_eq!(
            named.source.as_deref(),
            Some("Beans need sun.\nWater daily. ^abc123\n\n- Beds\n  - Tomatoes ^tom\n")
        );
        let existing = name(source, crate::Format::Markdown, 4, "zzz").expect("item");
        assert_eq!((existing.id.as_str(), existing.source), ("tom", None));
        let parent = name(source, crate::Format::Markdown, 3, "p1").expect("parent item");
        assert_eq!(
            parent.source.as_deref(),
            Some("Beans need sun.\nWater daily.\n\n- Beds ^p1\n  - Tomatoes ^tom\n")
        );
        assert_eq!(
            name(source, crate::Format::Markdown, 2, "x"),
            None,
            "a blank line"
        );
        assert_eq!(
            name(source, crate::Format::Markdown, 0, "tom"),
            None,
            "taken"
        );
        let asciidoc = "Para one.\n\n* Item\n";
        let above = name(asciidoc, crate::Format::AsciiDoc, 0, "p").expect("asciidoc paragraph");
        assert_eq!(above.source.as_deref(), Some("[#p]\nPara one.\n\n* Item\n"));
        assert_eq!(above.inserted_line, Some(0));
        let item = name(asciidoc, crate::Format::AsciiDoc, 2, "i").expect("asciidoc item");
        assert_eq!(item.source.as_deref(), Some("Para one.\n\n* [[i]]Item\n"));
        let again = name(
            item.source.as_deref().unwrap_or_default(),
            crate::Format::AsciiDoc,
            2,
            "j",
        );
        assert_eq!(again.map(|named| named.id), Some("i".to_owned()));
    }
}
