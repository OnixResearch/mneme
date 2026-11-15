//! What the table and board views of a preview show: each `mneme-view`
//! block's definition parsed and run over the committed note index.

/// The fenced-code language that marks a view.
pub const VIEW_LANGUAGE: &str = "mneme-view";
/// Views run for one note at most.
pub const PER_NOTE_LIMIT: usize = 8;

/// What one view shows, or why it shows nothing.
pub type Shown = Result<mneme_notes::listing::query::Shown, String>;

/// Every view of `blocks`, run over `index`, by definition.
pub fn of_blocks(
    index: &mneme_notes::vault::NoteIndex,
    blocks: &[super::Block],
) -> std::collections::BTreeMap<String, Shown> {
    blocks
        .iter()
        .filter_map(|block| match block {
            super::Block::View { definition } => Some(definition),
            super::Block::Heading { .. }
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
            | super::Block::Embed { .. }
            | super::Block::Table { .. } => None,
        })
        .take(PER_NOTE_LIMIT)
        .map(|definition| {
            let shown = mneme_notes::listing::query::parse(definition)
                .map(|view| mneme_notes::listing::query::run(index, &view));
            (definition.clone(), shown)
        })
        .collect()
}
