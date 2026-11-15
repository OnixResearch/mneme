//! What a `![[Note]]` embed in a Markdown preview shows: the note it names,
//! or the section under one of its headings, parsed for the preview.
//!
//! Embeds are resolved through the note index, so they show committed text,
//! and only one level deep: an embed inside an embedded note stays a link.

/// Embeds resolved for one note at most.
pub const PER_NOTE_LIMIT: usize = 16;
/// Blocks one embed shows at most.
pub const BLOCK_LIMIT: usize = 200;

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

/// What the embed `target` shows: the note it names, or the section under
/// the heading after its `#`.
pub fn resolve(index: &mneme_notes::vault::NoteIndex, target: &str) -> Embedded {
    let (note, heading) = target.split_once('#').unwrap_or((target, ""));
    let document = match index.resolve(note) {
        mneme_notes::linking::Resolution::Resolved(document) => document,
        mneme_notes::linking::Resolution::Ambiguous => {
            return Embedded::Missing("ambiguous embedded note".to_owned());
        }
        mneme_notes::linking::Resolution::Unresolved => {
            return Embedded::Missing("embedded note not found".to_owned());
        }
    };
    let (Some(summary), Some(source)) = (index.note(document), index.source(document)) else {
        return Embedded::Missing("embedded note is not readable".to_owned());
    };
    let blocks = super::parse_in(mneme_notes::Format::of_path(&summary.path), source);
    let heading = heading.trim();
    let blocks = if heading.is_empty() {
        blocks
    } else {
        match section(blocks, heading) {
            Some(blocks) => blocks,
            None => {
                return Embedded::Missing(format!("no heading \"{heading}\" in the embedded note"));
            }
        }
    };
    Embedded::Note {
        title: summary.title.clone(),
        blocks: blocks.into_iter().take(BLOCK_LIMIT).collect(),
    }
}

/// The level and text of a heading block.
fn heading_of(block: &super::Block) -> Option<(u8, &str)> {
    match block {
        super::Block::Heading { level, text } => Some((*level, text.as_str())),
        super::Block::Paragraph(_)
        | super::Block::List { .. }
        | super::Block::Code { .. }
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
