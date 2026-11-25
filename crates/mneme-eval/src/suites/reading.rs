//! Acceptance suite for reading notes on the phone: the rendered blocks of a
//! synced note, a wiki link followed from them, and Back through the trail.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhoneExpectation {
    notes: Vec<super::companion::SyncedNote>,
    open: String,
    /// The kind of each rendered block, in order.
    blocks: Vec<String>,
    link: String,
    /// The open note's title after the link and after the first Back.
    titles: Vec<String>,
    /// The route after the link, the first Back and the second Back.
    routes: Vec<String>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-rendered-link-opens-its-note-and-back-returns" => rendered_case(case),
        other => Err(format!("unknown reading acceptance case {other}")),
    }
}

/// Rendered notes and link navigation in the phone shell over a synced folder.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/reading", "phone-reading", run_case)
}

pub(super) fn kind(block: &mneme_desktop::preview::Block) -> &'static str {
    match block {
        mneme_desktop::preview::Block::Heading { .. } => "Heading",
        mneme_desktop::preview::Block::Paragraph(_) => "Paragraph",
        mneme_desktop::preview::Block::List { .. } => "List",
        mneme_desktop::preview::Block::Code { .. } => "Code",
        mneme_desktop::preview::Block::Math { .. } => "Math",
        mneme_desktop::preview::Block::Diagram { .. } => "Diagram",
        mneme_desktop::preview::Block::Footnotes { .. } => "Footnotes",
        mneme_desktop::preview::Block::Fallback { .. } => "Fallback",
        mneme_desktop::preview::Block::Quote(_) => "Quote",
        mneme_desktop::preview::Block::Admonition { .. } => "Admonition",
        mneme_desktop::preview::Block::Image { .. } => "Image",
        mneme_desktop::preview::Block::Rule => "Rule",
        mneme_desktop::preview::Block::Embed { .. } => "Embed",
        mneme_desktop::preview::Block::View { .. } => "View",
        mneme_desktop::preview::Block::Query { .. } => "Query",
        mneme_desktop::preview::Block::Table { .. } => "Table",
    }
}

fn rendered_case(case: &crate::cases::Case) -> Result<(), String> {
    let expected: PhoneExpectation = super::ui::decode(case)?;
    let mut opened = super::companion::open(&expected.notes)?;
    let document = opened
        .shell
        .listing()
        .and_then(|listing| {
            listing
                .notes
                .iter()
                .find(|note| note.title == expected.open)
        })
        .map(|note| note.document)
        .ok_or_else(|| format!("the phone listed no note titled {}", expected.open))?;
    opened
        .shell
        .update(mneme_desktop::shell::mobile::Message::OpenNote(document));
    let blocks: Vec<&str> = opened.shell.rendered().iter().map(kind).collect();
    if blocks != expected.blocks || opened.shell.is_source_shown() {
        return Err(format!("the phone rendered {blocks:?}"));
    }
    let steps = [
        mneme_desktop::shell::mobile::Message::OpenLink(expected.link.clone()),
        mneme_desktop::shell::mobile::Message::Back,
        mneme_desktop::shell::mobile::Message::Back,
    ];
    let mut titles = Vec::with_capacity(steps.len());
    let mut routes = Vec::with_capacity(steps.len());
    for step in steps {
        opened.shell.update(step);
        titles.push(opened.shell.open_title().unwrap_or_default().to_owned());
        routes.push(super::companion::route_name(opened.shell.route()).to_owned());
    }
    if titles.get(..2) != Some(expected.titles.as_slice()) || routes != expected.routes {
        return Err(format!("the phone went through {titles:?} and {routes:?}"));
    }
    Ok(())
}
