//! What a `![[Note]]` embed in a Markdown preview shows: the note it names,
//! the section under one of its headings, or one block named by its `^id`,
//! parsed for the preview. [`labelled`] gives Logseq's `((id))` references
//! the text of the block they name.
//!
//! Embeds are resolved through the note index, so they show committed text,
//! and only one level deep: an embed inside an embedded note stays a link.

/// Embeds resolved for one note at most.
pub const PER_NOTE_LIMIT: usize = 16;
/// Blocks one embed shows at most.
pub const BLOCK_LIMIT: usize = 200;
/// Blocks a hover card shows at most: the start of the note.
pub const CARD_BLOCK_LIMIT: usize = 12;

/// What one embed shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Embedded {
    /// The embedded note's title and its blocks, or one heading's section.
    Note {
        title: String,
        blocks: Vec<super::Block>,
    },
    /// Why the embed shows only a link.
    Missing(String),
}

/// Every embed of `blocks`, resolved through `index`, by target.
pub fn of_blocks(
    index: &mneme_notes::vault::NoteIndex,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, Embedded> {
    blocks
        .iter()
        .filter_map(|block| {
            let super::Block::Embed { target } = block else {
                return None;
            };
            Some(target)
        })
        .take(PER_NOTE_LIMIT)
        .map(|target| (target.clone(), resolve(index, target)))
        .collect()
}

/// Why a target shows no note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap<'a> {
    Ambiguous,
    NotFound,
    Unreadable,
    NoHeading(&'a str),
    NoBlock(&'a str),
}

/// What the embed `target` shows: the note it names, or the section under
/// the heading after its `#`.
pub fn resolve(index: &mneme_notes::vault::NoteIndex, target: &str) -> Embedded {
    let found = named(index, target)
        .and_then(|(document, heading)| shown(index, document, heading, BLOCK_LIMIT));
    found.unwrap_or_else(|gap| {
        Embedded::Missing(match gap {
            Gap::Ambiguous => "ambiguous embedded note".to_owned(),
            Gap::NotFound => "embedded note not found".to_owned(),
            Gap::Unreadable => "embedded note is not readable".to_owned(),
            Gap::NoHeading(heading) => format!("no heading \"{heading}\" in the embedded note"),
            Gap::NoBlock(id) => format!("no block ^{id} in the embedded note"),
        })
    })
}

/// What a hover card over the link `target` shows: the start of the note it
/// names, or of the section under the heading after its `#`.
pub fn glimpse(index: &mneme_notes::vault::NoteIndex, target: &str) -> Embedded {
    let found = named(index, target)
        .and_then(|(document, heading)| shown(index, document, heading, CARD_BLOCK_LIMIT));
    found.unwrap_or_else(|gap| Embedded::Missing(card_gap(gap)))
}

/// What a hover card over a list entry or graph node for `document` shows:
/// the start of the note.
pub fn glimpse_note(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
) -> Embedded {
    shown(index, document, "", CARD_BLOCK_LIMIT)
        .unwrap_or_else(|gap| Embedded::Missing(card_gap(gap)))
}

/// A hover card's words for a target that shows no note.
fn card_gap(gap: Gap<'_>) -> String {
    match gap {
        Gap::Ambiguous => "More than one note has this name; open the link to choose.".to_owned(),
        Gap::NotFound => "No note has this name yet.".to_owned(),
        Gap::Unreadable => "This note's committed text is not readable.".to_owned(),
        Gap::NoHeading(heading) => format!("The note has no heading \"{heading}\"."),
        Gap::NoBlock(id) => format!("The note has no block ^{id}."),
    }
}

/// The note `target` names before its `#`, and the heading after it.
fn named<'a>(
    index: &mneme_notes::vault::NoteIndex,
    target: &'a str,
) -> Result<(mneme_core::RecordId, &'a str), Gap<'a>> {
    let (note, heading) = target.split_once('#').unwrap_or((target, ""));
    match index.resolve(note) {
        mneme_notes::linking::Resolution::Resolved(document) => Ok((document, heading.trim())),
        mneme_notes::linking::Resolution::Ambiguous => Err(Gap::Ambiguous),
        mneme_notes::linking::Resolution::Unresolved => Err(Gap::NotFound),
    }
}

/// The committed blocks of `document`, of its section under `heading` when
/// that is not empty, or of the block a `^id` heading names, at most `limit`
/// of them.
fn shown<'a>(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
    heading: &'a str,
    limit: usize,
) -> Result<Embedded, Gap<'a>> {
    let (Some(summary), Some(source)) = (index.note(document), index.source(document)) else {
        return Err(Gap::Unreadable);
    };
    let format = mneme_notes::Format::of_path(&summary.path);
    let blocks = match heading.strip_prefix('^') {
        Some(id) => block(index, document, id, format, source).ok_or(Gap::NoBlock(id))?,
        None if heading.is_empty() => super::parse_in(format, source),
        None => section(super::parse_in(format, source), heading).ok_or(Gap::NoHeading(heading))?,
    };
    Ok(Embedded::Note {
        title: summary.title.clone(),
        blocks: blocks.into_iter().take(limit).collect(),
    })
}

/// The blocks of the block `id` names in `document`: its lines, without the
/// indent they share, parsed on their own, so a list item shows with its
/// children.
fn block(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
    id: &str,
    format: mneme_notes::Format,
    source: &str,
) -> Option<Vec<super::Block>> {
    let marker = index.markers(document)?.find(id)?;
    let lines: Vec<&str> = source.split('\n').collect();
    let slice = lines.get(marker.lines.clone())?;
    let indent = slice
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len().saturating_sub(line.trim_start().len()))
        .min()
        .unwrap_or(0);
    let text = slice
        .iter()
        .map(|line| line.get(indent..).unwrap_or_else(|| line.trim_start()))
        .collect::<Vec<_>>()
        .join("\n");
    Some(super::parse_in(format, &text))
}

/// Characters a `((id))` reference shows of the block it names at most.
pub const REFERENCE_LABEL_LIMIT: usize = 80;

/// `blocks` with every `((id))` reference labelled by the text of the block
/// it names, when exactly one note in `index` holds the id; a reference that
/// names no block, or more than one, keeps showing its id.
pub fn labelled(
    blocks: Vec<super::Block>,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> Vec<super::Block> {
    blocks
        .into_iter()
        .map(|block| relabel_block(block, index, from))
        .collect()
}

/// One block with every `((id))` reference labelled.
fn relabel_block(
    block: super::Block,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> super::Block {
    match block {
        super::Block::Paragraph(spans) => {
            super::Block::Paragraph(relabel_spans(spans, index, from))
        }
        super::Block::List { kind, items } => super::Block::List {
            kind,
            items: relabel_items(items, index, from),
        },
        super::Block::Quote(lines) => super::Block::Quote(
            lines
                .into_iter()
                .map(|spans| relabel_spans(spans, index, from))
                .collect(),
        ),
        super::Block::Admonition { kind, spans } => super::Block::Admonition {
            kind,
            spans: relabel_spans(spans, index, from),
        },
        super::Block::Table {
            header,
            rows,
            is_truncated,
        } => relabel_table(header, rows, is_truncated, index, from),
        other @ (super::Block::Heading { .. }
        | super::Block::Code { .. }
        | super::Block::Math { .. }
        | super::Block::Diagram { .. }
        | super::Block::Footnotes { .. }
        | super::Block::Fallback { .. }
        | super::Block::Image { .. }
        | super::Block::Rule
        | super::Block::Embed { .. }
        | super::Block::View { .. }
        | super::Block::Query { .. }) => other,
    }
}

/// One list item with every `((id))` reference labelled.
fn relabel_items(
    items: Vec<super::ListItem>,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> Vec<super::ListItem> {
    items
        .into_iter()
        .map(|item| super::ListItem {
            spans: relabel_spans(item.spans, index, from),
            ..item
        })
        .collect()
}

/// One table with every `((id))` reference labelled.
fn relabel_table(
    header: Option<Vec<Vec<super::Span>>>,
    rows: Vec<Vec<Vec<super::Span>>>,
    is_truncated: bool,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> super::Block {
    super::Block::Table {
        header: header.map(|cells| relabel_row(cells, index, from)),
        rows: rows
            .into_iter()
            .map(|row| relabel_row(row, index, from))
            .collect(),
        is_truncated,
    }
}

/// One table row's cells with every `((id))` reference labelled.
fn relabel_row(
    row: Vec<Vec<super::Span>>,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> Vec<Vec<super::Span>> {
    row.into_iter()
        .map(|cell| relabel_spans(cell, index, from))
        .collect()
}

/// Inline spans with every `((id))` reference labelled.
fn relabel_spans(
    spans: Vec<super::Span>,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> Vec<super::Span> {
    spans
        .into_iter()
        .map(|span| relabel_span(span, index, from))
        .collect()
}

/// One inline span with a `((id))` reference labelled.
fn relabel_span(
    span: super::Span,
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
) -> super::Span {
    match span {
        super::Span::Link {
            target,
            wiki: true,
            label,
        } if target.starts_with("((") => super::Span::Link {
            label: reference_label(index, from, &target).unwrap_or(label),
            target,
            wiki: true,
        },
        other => other,
    }
}

/// The first line of text of the block a `((id))` target names, shortened.
fn reference_label(
    index: &mneme_notes::vault::NoteIndex,
    from: mneme_core::RecordId,
    target: &str,
) -> Option<String> {
    let reference = mneme_notes::linking::blocks::parse_target(target)?;
    let mneme_notes::linking::blocks::Found::Block { document, lines } =
        index.find_block(from, &reference)
    else {
        return None;
    };
    let line = index.source(document)?.split('\n').nth(lines.start)?;
    let text = mneme_notes::editing::outline::lists::item_text(line).unwrap_or_else(|| {
        mneme_notes::linking::blocks::without_marker(line.trim())
            .trim_start_matches('#')
            .trim()
            .to_owned()
    });
    let mut shown: String = text.chars().take(REFERENCE_LABEL_LIMIT).collect();
    if text.chars().count() > REFERENCE_LABEL_LIMIT {
        shown.push('…');
    }
    (!shown.is_empty()).then_some(shown)
}

/// The level and text of a heading block.
fn heading_of(block: &super::Block) -> Option<(u8, &str)> {
    let super::Block::Heading { level, text } = block else {
        return None;
    };
    Some((*level, text.as_str()))
}

/// The blocks from the heading named `heading` up to the next heading of
/// the same or a higher level.
fn section(blocks: Vec<super::Block>, heading: &str) -> Option<Vec<super::Block>> {
    let wanted = mneme_notes::linking::normalize(heading);
    let start = blocks.iter().position(|block| {
        heading_of(block).is_some_and(|(_, text)| mneme_notes::linking::normalize(text) == wanted)
    })?;
    let (level, _) = blocks.get(start).and_then(heading_of)?;
    let end = blocks
        .iter()
        .enumerate()
        .skip(start.saturating_add(1))
        .find(|(_, block)| heading_of(block).is_some_and(|(other, _)| other <= level))
        .map_or(blocks.len(), |(position, _)| position);
    Some(blocks.into_iter().take(end).skip(start).collect())
}
