//! What a `![[Note]]` embed in a Markdown preview shows: the note it names,
//! or the section under one of its headings, parsed for the preview.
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
        .filter_map(|block| match block {
            super::Block::Embed { target } => Some(target),
            super::Block::View { .. }
            | super::Block::Heading { .. }
            | super::Block::Paragraph(_)
            | super::Block::List { .. }
            | super::Block::Code { .. }
            | super::Block::Math { .. }
            | super::Block::Diagram { .. }
            | super::Block::Footnotes { .. }
            | super::Block::Fallback { .. }
            | super::Block::Quote(_)
            | super::Block::Admonition { .. }
            | super::Block::Image { .. }
            | super::Block::Rule
            | super::Block::Table { .. } => None,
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

/// The committed blocks of `document`, or of its section under `heading`
/// when that is not empty, at most `limit` of them.
fn shown<'a>(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
    heading: &'a str,
    limit: usize,
) -> Result<Embedded, Gap<'a>> {
    let (Some(summary), Some(source)) = (index.note(document), index.source(document)) else {
        return Err(Gap::Unreadable);
    };
    let blocks = super::parse_in(mneme_notes::Format::of_path(&summary.path), source);
    let blocks = if heading.is_empty() {
        blocks
    } else {
        section(blocks, heading).ok_or(Gap::NoHeading(heading))?
    };
    Ok(Embedded::Note {
        title: summary.title.clone(),
        blocks: blocks.into_iter().take(limit).collect(),
    })
}

/// The level and text of a heading block.
fn heading_of(block: &super::Block) -> Option<(u8, &str)> {
    match block {
        super::Block::Heading { level, text } => Some((*level, text.as_str())),
        super::Block::Paragraph(_)
        | super::Block::List { .. }
        | super::Block::Code { .. }
        | super::Block::Math { .. }
        | super::Block::Diagram { .. }
        | super::Block::Footnotes { .. }
        | super::Block::Fallback { .. }
        | super::Block::Quote(_)
        | super::Block::Admonition { .. }
        | super::Block::Image { .. }
        | super::Block::Rule
        | super::Block::Embed { .. }
        | super::Block::View { .. }
        | super::Block::Table { .. } => None,
    }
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
