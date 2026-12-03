//! Acceptance suite for block references and outliner editing: block ids read
//! from both formats, references resolved through a real vault's index, an
//! embedded list item, block links kept across a rename, outliner moves, and
//! naming a block only once.

use serde::Deserialize;

/// Notes one fixture vault holds at most.
const FIXTURE_NOTE_LIMIT: usize = 64;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    path: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IdsExpectation {
    format: String,
    source: String,
    /// Each id with its block's first line and end line, in source order.
    ids: Vec<(String, usize, usize)>,
    duplicates: Vec<(String, usize)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResolutionExpectation {
    notes: Vec<Note>,
    from: String,
    /// Each reference as written and where it leads: `Title:start-end` for a
    /// block, or why it leads to none.
    found: Vec<(String, String)>,
    /// A note saved again with its block moved, and where the first
    /// reference then leads.
    edit: Note,
    moved: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EmbedExpectation {
    notes: Vec<Note>,
    target: String,
    /// The depth and text of each embedded list item.
    items: Vec<(usize, String)>,
    missing_target: String,
    missing_reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameExpectation {
    notes: Vec<Note>,
    target: String,
    new_title: String,
    new_path: String,
    source_note: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OutlinerExpectation {
    source: String,
    /// A command at a caret line and column and the source it gives, each
    /// applied to the result of the one before; `None` when it is refused.
    steps: Vec<(String, usize, usize, Option<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NamingExpectation {
    format: String,
    source: String,
    line: usize,
    fresh: String,
    expected: String,
    second_fresh: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "markdown-blocks-are-named-in-their-text" | "asciidoc-blocks-are-named-by-anchors" => {
            ids_case(case)
        }
        "block-links-resolve-through-the-index" => resolution_case(case),
        "an-embedded-list-item-shows-its-children" => embed_case(case),
        "renaming-a-note-keeps-its-block-links" => rename_case(case),
        "outliner-edits-move-items-with-their-children" => outliner_case(case),
        "copying-a-block-link-names-the-block-once" => naming_case(case),
        other => Err(format!("unknown block acceptance case {other}")),
    }
}

/// Block identity, resolution, embeds, renames and outliner edits over
/// production code and a real vault.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/blocks", "block-references", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

/// A fresh vault holding `notes` at their paths, by title.
fn vault_with(
    notes: &[Note],
) -> Result<
    (
        tempfile::TempDir,
        mneme_desktop::notes::Vault,
        std::collections::HashMap<String, mneme_core::RecordId>,
    ),
    String,
> {
    let (temp, _root, vault) = super::ui::fresh_vault()?;
    let mut documents =
        std::collections::HashMap::with_capacity(notes.len().min(FIXTURE_NOTE_LIMIT));
    for note in notes.iter().take(FIXTURE_NOTE_LIMIT) {
        documents.insert(note.title.clone(), create_authored_note(&vault, note)?);
    }
    Ok((temp, vault, documents))
}

/// Commit one fixture note at its path, in the path's own format.
fn create_authored_note(
    vault: &mneme_desktop::notes::Vault,
    note: &Note,
) -> Result<mneme_core::RecordId, String> {
    let format = mneme_notes::Format::of_path(&note.path);
    vault
        .create_note_at_path(
            &note.path,
            mneme_desktop::notes::creation::AuthoredNote {
                title: &note.title,
                format,
                source: &note.source,
            },
        )
        .map_err(|error| error.to_string())
}

fn document_of(
    documents: &std::collections::HashMap<String, mneme_core::RecordId>,
    title: &str,
) -> Result<mneme_core::RecordId, String> {
    documents
        .get(title)
        .copied()
        .ok_or_else(|| format!("no note titled {title}"))
}

fn ids_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: IdsExpectation = super::ui::decode(case)?;
    let markers = mneme_notes::linking::blocks::markers(
        &expectation.source,
        format_named(&expectation.format)?,
    );
    let ids: Vec<(String, usize, usize)> = markers
        .found
        .into_iter()
        .map(|marker| (marker.id, marker.lines.start, marker.lines.end))
        .collect();
    if ids != expectation.ids {
        return Err(format!("the source names {ids:?}"));
    }
    if markers.duplicates != expectation.duplicates {
        return Err(format!("the duplicates are {:?}", markers.duplicates));
    }
    Ok(())
}

/// Where `found` leads, as the fixture writes it.
fn outcome(
    index: &mneme_notes::vault::NoteIndex,
    checked: &mneme_notes::linking::blocks::Checked,
) -> String {
    match &checked.found {
        mneme_notes::linking::blocks::Found::Block { document, lines } => format!(
            "{}:{}-{}",
            index
                .note(*document)
                .map_or("?", |note| note.title.as_str()),
            lines.start,
            lines.end
        ),
        other @ (mneme_notes::linking::blocks::Found::Note(_)
        | mneme_notes::linking::blocks::Found::Missing
        | mneme_notes::linking::blocks::Found::Ambiguous) => {
            other.problem(&checked.reference).unwrap_or_default()
        }
    }
}

fn resolution_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ResolutionExpectation = super::ui::decode(case)?;
    let (_temp, vault, documents) = vault_with(&expectation.notes)?;
    let from = document_of(&documents, &expectation.from)?;
    let found = |vault: &mneme_desktop::notes::Vault| -> Result<Vec<(String, String)>, String> {
        let index = vault.index().map_err(|error| error.to_string())?;
        let report = index
            .links(from)
            .ok_or_else(|| "the referring note has no link report".to_owned())?;
        Ok(report
            .blocks
            .iter()
            .map(|checked| (checked.reference.text.clone(), outcome(&index, checked)))
            .collect())
    };
    let before = found(&vault)?;
    if before != expectation.found {
        return Err(format!("the references lead to {before:?}"));
    }
    let edited = document_of(&documents, &expectation.edit.title)?;
    super::ui::save_note(&vault, edited, &expectation.edit.source)?;
    let after = found(&vault)?;
    if after.first().map(|(_, outcome)| outcome.as_str()) != Some(expectation.moved.as_str()) {
        return Err(format!("after the edit the references lead to {after:?}"));
    }
    Ok(())
}

/// The text of a run of preview spans.
fn plain(spans: &[mneme_desktop::preview::Span]) -> String {
    spans
        .iter()
        .map(|span| match span {
            mneme_desktop::preview::Span::Text(text)
            | mneme_desktop::preview::Span::Strong(text)
            | mneme_desktop::preview::Span::Emphasis(text)
            | mneme_desktop::preview::Span::Code(text) => text.clone(),
            mneme_desktop::preview::Span::Link { label, .. }
            | mneme_desktop::preview::Span::FootnoteReference { label, .. } => label.clone(),
            mneme_desktop::preview::Span::Math { source, .. } => source.clone(),
            mneme_desktop::preview::Span::LineBreak => " ".to_owned(),
        })
        .collect()
}

fn embed_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: EmbedExpectation = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let mneme_desktop::preview::transclusion::Embedded::Note { blocks, .. } =
        mneme_desktop::preview::transclusion::resolve(&index, &expectation.target)
    else {
        return Err("the block embed shows no note".to_owned());
    };
    let items: Vec<(usize, String)> = blocks
        .iter()
        .filter_map(|block| {
            if let mneme_desktop::preview::Block::List { items, .. } = block {
                Some(items)
            } else {
                None
            }
        })
        .flatten()
        .map(|item| (item.depth, plain(&item.spans)))
        .collect();
    if blocks.len() != 1 || items != expectation.items {
        return Err(format!(
            "the embed shows {} blocks with items {items:?}",
            blocks.len()
        ));
    }
    match mneme_desktop::preview::transclusion::resolve(&index, &expectation.missing_target) {
        mneme_desktop::preview::transclusion::Embedded::Missing(reason)
            if reason == expectation.missing_reason =>
        {
            Ok(())
        }
        other => Err(format!("a missing block embeds as {other:?}")),
    }
}

fn rename_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameExpectation = super::ui::decode(case)?;
    let (_temp, vault, documents) = vault_with(&expectation.notes)?;
    let target = document_of(&documents, &expectation.target)?;
    let source = document_of(&documents, &expectation.source_note)?;
    vault
        .rename_note(
            target,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.new_title,
                path: &expectation.new_path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_relinked_blocks(&vault, source, &expectation.expected_source)
}

fn verify_relinked_blocks(
    vault: &mneme_desktop::notes::Vault,
    source: mneme_core::RecordId,
    expected: &str,
) -> Result<(), String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    let actual = index.source(source).unwrap_or_default();
    if actual != expected {
        return Err(format!("the referring note became {actual:?}"));
    }
    if !all_blocks_resolve(&index, source) {
        return Err("a block link stopped resolving after the rename".to_owned());
    }
    Ok(())
}

fn all_blocks_resolve(index: &mneme_notes::vault::NoteIndex, source: mneme_core::RecordId) -> bool {
    index.links(source).is_some_and(|report| {
        report.blocks.iter().all(|checked| {
            matches!(
                checked.found,
                mneme_notes::linking::blocks::Found::Block { .. }
            )
        })
    })
}

fn shift_named(name: &str) -> Result<mneme_notes::editing::outline::lists::Shift, String> {
    match name {
        "indent" => Ok(mneme_notes::editing::outline::lists::Shift::Indent),
        "outdent" => Ok(mneme_notes::editing::outline::lists::Shift::Outdent),
        "up" => Ok(mneme_notes::editing::outline::lists::Shift::Up),
        "down" => Ok(mneme_notes::editing::outline::lists::Shift::Down),
        other => Err(format!("unknown outliner command {other}")),
    }
}

fn outliner_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: OutlinerExpectation = super::ui::decode(case)?;
    let mut source = expectation.source;
    for (command, line, column, expected) in expectation.steps {
        let shifted = mneme_notes::editing::outline::lists::shift(
            &source,
            line,
            column,
            shift_named(&command)?,
        );
        match (shifted, expected) {
            (Some(shifted), Some(expected)) if shifted.source == expected => {
                source = shifted.source
            }
            (None, None) => {}
            (shifted, expected) => {
                return Err(format!(
                    "{command} at line {line} gave {:?}, not {expected:?}",
                    shifted.map(|shifted| shifted.source)
                ));
            }
        }
    }
    Ok(())
}

fn naming_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: NamingExpectation = super::ui::decode(case)?;
    let format = format_named(&expectation.format)?;
    let named = mneme_notes::linking::blocks::name(
        &expectation.source,
        format,
        expectation.line,
        &expectation.fresh,
    )
    .ok_or_else(|| "the line's block could not be named".to_owned())?;
    if named.id != expectation.fresh
        || named.source.as_deref() != Some(expectation.expected.as_str())
    {
        return Err(format!("naming gave {named:?}"));
    }
    let again = mneme_notes::linking::blocks::name(
        &expectation.expected,
        format,
        expectation.line,
        &expectation.second_fresh,
    )
    .ok_or_else(|| "the named block could not be named again".to_owned())?;
    if again.id != expectation.fresh || again.source.is_some() {
        return Err(format!("naming a named block gave {again:?}"));
    }
    Ok(())
}
