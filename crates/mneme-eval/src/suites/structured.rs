//! Acceptance suite for structured views: note properties read from and
//! written to front matter or header attributes, table and board views run
//! over the vault, a board card moved by committing its property, refused view
//! definitions, the link graph, and view fences in the Markdown preview.
//!
//! Each case runs production code: the `mneme_notes` property, view and graph
//! cores over a real vault index, the desktop vault's property write, and the
//! desktop Markdown preview.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PropertyExpectation {
    source: String,
    format: String,
    /// Name, value and kind of each property read.
    properties: Vec<(String, String, String)>,
    /// A property set, and the source after it.
    set: (String, String),
    after_set: String,
    removed: String,
    after_remove: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TableExpectation {
    notes: Vec<Note>,
    view: String,
    /// Each row's title and cells, in order.
    rows: Vec<(String, Vec<String>)>,
    total: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BoardExpectation {
    notes: Vec<Note>,
    view: String,
    /// Each lane's value and its titles, in order.
    lanes: Vec<(String, Vec<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MoveExpectation {
    notes: Vec<Note>,
    moved: String,
    name: String,
    value: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RefusalExpectation {
    /// Each definition and the error it is refused with.
    views: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GraphExpectation {
    notes: Vec<Note>,
    center: String,
    around: Vec<String>,
    whole: Vec<String>,
    edges: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FenceExpectation {
    preview: String,
    blocks: Vec<String>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "properties-are-read-and-written" => property_case(case),
        "a-table-view-filters-sorts-and-fills-columns" => table_case(case),
        "a-board-groups-notes-into-lanes" => board_case(case),
        "a-card-moves-by-committing-its-property" => move_case(case),
        "a-malformed-view-is-refused" => refusal_case(case),
        "the-graph-follows-links" => graph_case(case),
        "view-fences-become-views" => fence_case(case),
        other => Err(format!("unknown structured view acceptance case {other}")),
    }
}

/// Structured views over the production cores, vault and preview.
pub fn views(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/structured", "structured-views", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

fn kind_named(kind: mneme_notes::vault::properties::Kind) -> &'static str {
    match kind {
        mneme_notes::vault::properties::Kind::Text => "text",
        mneme_notes::vault::properties::Kind::Number => "number",
        mneme_notes::vault::properties::Kind::Date => "date",
        mneme_notes::vault::properties::Kind::Checkbox => "checkbox",
        mneme_notes::vault::properties::Kind::List => "list",
        mneme_notes::vault::properties::Kind::Link => "link",
    }
}

/// A fresh vault holding Markdown `notes`, and each note's identity by title.
fn vault_with(
    notes: &[Note],
) -> Result<
    (
        tempfile::TempDir,
        mneme_desktop::notes::Vault,
        std::collections::BTreeMap<String, mneme_core::RecordId>,
    ),
    String,
> {
    let (temp, _root, vault) = super::ui::fresh_vault()?;
    let documents = notes
        .iter()
        .map(|note| {
            let document = vault
                .create_note(&note.title, mneme_notes::Format::Markdown)
                .map_err(|error| error.to_string())?;
            super::ui::save_note(&vault, document, &note.source)?;
            Ok((note.title.clone(), document))
        })
        .collect::<Result<std::collections::BTreeMap<String, mneme_core::RecordId>, String>>()?;
    Ok((temp, vault, documents))
}

fn property_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PropertyExpectation = super::ui::decode(case)?;
    let format = format_named(&expectation.format)?;
    let read: Vec<(String, String, String)> =
        mneme_notes::vault::properties::of_source(&expectation.source, format)
            .into_iter()
            .map(|property| {
                (
                    property.name,
                    property.value,
                    kind_named(property.kind).to_owned(),
                )
            })
            .collect();
    if read != expectation.properties {
        return Err(format!("the properties read are {read:?}"));
    }
    let (name, value) = &expectation.set;
    let set = mneme_notes::vault::properties::set(&expectation.source, format, name, value);
    if set.as_deref() != Some(expectation.after_set.as_str()) {
        return Err(format!("setting {name} gave {set:?}"));
    }
    let removed =
        mneme_notes::vault::properties::remove(&expectation.source, format, &expectation.removed);
    if removed.as_deref() != Some(expectation.after_remove.as_str()) {
        return Err(format!("removing {} gave {removed:?}", expectation.removed));
    }
    Ok(())
}

fn table_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TableExpectation = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let view = mneme_notes::listing::query::parse(&expectation.view)?;
    let shown = mneme_notes::listing::query::run(&index, &view);
    let rows: Vec<(String, Vec<String>)> = shown
        .rows
        .iter()
        .map(|row| (row.note.title.clone(), row.cells.clone()))
        .collect();
    if rows != expectation.rows || shown.total != expectation.total {
        return Err(format!("the table shows {rows:?} of {}", shown.total));
    }
    Ok(())
}

fn lanes_of(shown: &mneme_notes::listing::query::Shown) -> Vec<(String, Vec<String>)> {
    shown
        .lanes
        .iter()
        .map(|lane| {
            (
                lane.value.clone(),
                lane.rows.iter().map(|row| row.note.title.clone()).collect(),
            )
        })
        .collect()
}

fn board_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: BoardExpectation = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let view = mneme_notes::listing::query::parse(&expectation.view)?;
    let lanes = lanes_of(&mneme_notes::listing::query::run(&index, &view));
    if lanes != expectation.lanes {
        return Err(format!("the board shows {lanes:?}"));
    }
    Ok(())
}

fn move_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MoveExpectation = super::ui::decode(case)?;
    let (_temp, vault, documents) = vault_with(&expectation.notes)?;
    let moved = documents
        .get(&expectation.moved)
        .copied()
        .ok_or_else(|| format!("no note titled {}", expectation.moved))?;
    vault
        .set_property(moved, &expectation.name, &expectation.value)
        .map_err(|error| error.to_string())?;
    let source = vault
        .open_note(moved)
        .map_err(|error| error.to_string())?
        .state()
        .source
        .clone();
    if source != expectation.source {
        return Err(format!("the moved note committed {source:?}"));
    }
    let mut controller = vault.open_note(moved).map_err(|error| error.to_string())?;
    controller
        .set_draft(format!("{source}\nUnsaved.\n"))
        .map_err(|error| error.to_string())?;
    if vault
        .set_property(moved, &expectation.name, "other")
        .is_ok()
    {
        return Err("a note with unsaved changes was changed under its draft".to_owned());
    }
    Ok(())
}

fn refusal_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RefusalExpectation = super::ui::decode(case)?;
    for (definition, error) in &expectation.views {
        match mneme_notes::listing::query::parse(definition) {
            Ok(_) => return Err(format!("{definition:?} was accepted")),
            Err(found) if found != *error => {
                return Err(format!("{definition:?} was refused with {found:?}"));
            }
            Err(_) => {}
        }
    }
    Ok(())
}

fn graph_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: GraphExpectation = super::ui::decode(case)?;
    let (_temp, vault, documents) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let center = documents
        .get(&expectation.center)
        .copied()
        .ok_or_else(|| format!("no note titled {}", expectation.center))?;
    let titles = |drawing: &mneme_notes::listing::graph::Drawing| -> Vec<String> {
        drawing
            .nodes
            .iter()
            .map(|node| node.title.clone())
            .collect()
    };
    let around = mneme_notes::listing::graph::around(
        &index,
        center,
        2,
        &mneme_notes::listing::graph::Lens::unfiltered(),
    );
    let whole = mneme_notes::listing::graph::whole(
        &index,
        &mneme_notes::listing::graph::Lens::unfiltered(),
    );
    // Notes at the same distance follow their identities, so the
    // neighbourhood is compared as a set; the vault graph orders by links.
    let mut reached = titles(&around);
    reached.sort();
    if reached != expectation.around || titles(&whole) != expectation.whole {
        return Err(format!(
            "the graph shows {:?} around and {:?} in all",
            titles(&around),
            titles(&whole)
        ));
    }
    if whole.edges.len() != expectation.edges
        || whole
            != mneme_notes::listing::graph::whole(
                &index,
                &mneme_notes::listing::graph::Lens::unfiltered(),
            )
    {
        return Err(format!(
            "the vault graph has {} links or moves between runs",
            whole.edges.len()
        ));
    }
    Ok(())
}

fn fence_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: FenceExpectation = super::ui::decode(case)?;
    let blocks = fence_blocks(&expectation.preview);
    if blocks != expectation.blocks {
        return Err(format!("the preview blocks are {blocks:?}"));
    }
    Ok(())
}

/// The block kinds a fence example produces, in source order.
fn fence_blocks(preview: &str) -> Vec<String> {
    mneme_desktop::preview::parse_in(mneme_notes::Format::Markdown, preview)
        .iter()
        .map(describe_block)
        .collect()
}

fn describe_block(block: &mneme_desktop::preview::Block) -> String {
    match block {
        mneme_desktop::preview::Block::View { definition } => format!("view:{definition}"),
        mneme_desktop::preview::Block::Code { language, .. } => {
            format!("code:{}", language.as_deref().unwrap_or_default())
        }
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::Paragraph(_)
        | mneme_desktop::preview::Block::List { .. }
        | mneme_desktop::preview::Block::Math { .. }
        | mneme_desktop::preview::Block::Diagram { .. }
        | mneme_desktop::preview::Block::Footnotes { .. }
        | mneme_desktop::preview::Block::Fallback { .. }
        | mneme_desktop::preview::Block::Quote(_)
        | mneme_desktop::preview::Block::Admonition { .. }
        | mneme_desktop::preview::Block::Image { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Embed { .. }
        | mneme_desktop::preview::Block::Query { .. }
        | mneme_desktop::preview::Block::Table { .. } => "other".to_owned(),
    }
}
