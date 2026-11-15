//! Acceptance suite for graph filters: a filter of words, tags and paths
//! applies to the whole vault and the local graph, orphans and archived notes
//! are drawn on request, groups follow tags or folders without changing the
//! layout, and the local graph reaches one to three links.
//!
//! The cases build real notes in a workspace and draw the vault's note index
//! through the notes core.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoteSource {
    title: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Drawn {
    query: String,
    should_hide_orphans: bool,
    should_show_archived: bool,
    /// `plain`, `tag` or `folder`.
    grouping: String,
    /// The center's title for a local graph, or none for the whole vault.
    center: Option<String>,
    depth: u32,
    /// The titles drawn, in order, each with its group.
    expected: Vec<(String, Option<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LensExpectation {
    notes: Vec<NoteSource>,
    /// Titles of notes to archive after saving.
    archived: Vec<String>,
    drawings: Vec<Drawn>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-filter-applies-to-both-scopes"
        | "orphans-and-archived-notes-are-drawn-on-request"
        | "groups-follow-tags-or-folders-and-keep-the-layout"
        | "the-local-graph-reaches-one-to-three-links" => lens_case(case),
        other => Err(format!("unknown graph filter acceptance case {other}")),
    }
}

/// Graph filters over the notes core and a real vault.
pub fn filters(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/lens", "graph-filters", run_case)
}

fn lens_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LensExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let titled = expectation
        .notes
        .iter()
        .map(|note| {
            let document = vault
                .create_note(&note.title, mneme_notes::Format::Markdown)
                .map_err(|error| error.to_string())?;
            let mut controller = vault
                .open_note(document)
                .map_err(|error| error.to_string())?;
            controller
                .set_draft(&note.source)
                .map_err(|error| error.to_string())?;
            controller.save_draft().map_err(|error| error.to_string())?;
            Ok((note.title.clone(), document))
        })
        .collect::<Result<std::collections::BTreeMap<String, mneme_core::RecordId>, String>>()?;
    for title in &expectation.archived {
        let document = titled.get(title).ok_or(format!("no note {title}"))?;
        vault
            .archive_note(*document)
            .map_err(|error| error.to_string())?;
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    for drawn in &expectation.drawings {
        check_drawn(&index, &titled, drawn)?;
    }
    Ok(())
}

/// Draw `drawn`'s graph, compare its notes and groups, and check that
/// grouping moved no note.
fn check_drawn(
    index: &mneme_notes::vault::NoteIndex,
    titled: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    drawn: &Drawn,
) -> Result<(), String> {
    let lens = mneme_notes::listing::graph::Lens {
        query: drawn.query.clone(),
        should_show_orphans: !drawn.should_hide_orphans,
        should_show_archived: drawn.should_show_archived,
        grouping: match drawn.grouping.as_str() {
            "tag" => mneme_notes::listing::graph::Grouping::Tag,
            "folder" => mneme_notes::listing::graph::Grouping::Folder,
            "plain" => mneme_notes::listing::graph::Grouping::Plain,
            other => return Err(format!("unknown grouping {other}")),
        },
    };
    let drawing = draw(index, titled, drawn, &lens)?;
    let found: Vec<(String, Option<String>)> = drawing
        .nodes
        .iter()
        .map(|node| (node.title.clone(), node.group.clone()))
        .collect();
    if found != drawn.expected {
        return Err(format!("{:?} drew {found:?}", drawn.query));
    }
    let plain = mneme_notes::listing::graph::Lens {
        grouping: mneme_notes::listing::graph::Grouping::Plain,
        ..lens
    };
    let place = |graph: &mneme_notes::listing::graph::Drawing| -> Vec<(u32, u32)> {
        graph
            .nodes
            .iter()
            .map(|node| (node.x.to_bits(), node.y.to_bits()))
            .collect()
    };
    if place(&draw(index, titled, drawn, &plain)?) != place(&drawing) {
        return Err(format!("grouping {:?} moved the notes", drawn.grouping));
    }
    Ok(())
}

/// The local graph around `drawn`'s center, or the whole vault, through `lens`.
fn draw(
    index: &mneme_notes::vault::NoteIndex,
    titled: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    drawn: &Drawn,
    lens: &mneme_notes::listing::graph::Lens,
) -> Result<mneme_notes::listing::graph::Drawing, String> {
    Ok(match &drawn.center {
        Some(center) => {
            let document = titled.get(center).ok_or(format!("no note {center}"))?;
            mneme_notes::listing::graph::around(index, *document, drawn.depth, lens)
        }
        None => mneme_notes::listing::graph::whole(index, lens),
    })
}
