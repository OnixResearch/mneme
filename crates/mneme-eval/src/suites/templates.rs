//! Acceptance cases for template creation, insertion bodies, unknown fields
//! and exclusion from ordinary note projections.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Moment {
    year: i64,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Creation {
    title: String,
    format: String,
    template: String,
    moment: Moment,
    expected_source: String,
    expected_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FillExpectation {
    title: String,
    template: String,
    moment: Moment,
    expected: String,
    unknown: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BodyExpectation {
    template: String,
    format: String,
    expected_body: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    path: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectionExpectation {
    template: Note,
    ordinary: Note,
    search: String,
    expected_search: Vec<String>,
    expected_view: Vec<String>,
    expected_graph: Vec<String>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "new-note-from-template-fills-variables-and-copies-front-matter" => creation_case(case),
        "insert-template-uses-only-the-body" => body_case(case),
        "unknown-template-variables-remain-and-are-reported" => unknown_case(case),
        "templates-are-excluded-from-views-and-graph" => projection_case(case),
        other => Err(format!("unknown note template acceptance case {other}")),
    }
}

/// Template behavior over the production notes core and desktop vault.
pub fn notes(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/templates", "note-templates", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

fn moment(expectation: &Moment) -> Result<mneme_notes::vault::calendar::DateTime, String> {
    let date = mneme_notes::vault::calendar::Date::new(
        expectation.year,
        expectation.month,
        expectation.day,
    )
    .ok_or_else(|| "fixture has an invalid calendar date".to_owned())?;
    if expectation.hour > 23 || expectation.minute > 59 {
        return Err("fixture has an invalid clock time".to_owned());
    }
    Ok(mneme_notes::vault::calendar::DateTime {
        date,
        hour: expectation.hour,
        minute: expectation.minute,
    })
}

fn creation_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Creation = super::ui::decode(case)?;
    let filled = require_filled_template(&expectation)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let document = create_template_note(&vault, &expectation, &filled.text)?;
    require_created_template(&vault, &expectation, document)?;
    Ok(())
}

fn require_filled_template(
    expectation: &Creation,
) -> Result<mneme_notes::vault::templates::Filled, String> {
    let date_time = moment(&expectation.moment)?;
    let filled =
        mneme_notes::vault::templates::fill(&expectation.template, &expectation.title, date_time);
    if !filled.unknown.is_empty() || filled.text != expectation.expected_source {
        return Err(format!(
            "template filled as {:?} with {:?}",
            filled.text, filled.unknown
        ));
    }
    Ok(filled)
}

fn create_template_note(
    vault: &mneme_desktop::notes::Vault,
    expectation: &Creation,
    source: &str,
) -> Result<mneme_core::RecordId, String> {
    vault
        .create_note_from_source(mneme_desktop::notes::creation::AuthoredNote {
            title: &expectation.title,
            format: format_named(&expectation.format)?,
            source,
        })
        .map_err(|error| error.to_string())
}

fn require_created_template(
    vault: &mneme_desktop::notes::Vault,
    expectation: &Creation,
    document: mneme_core::RecordId,
) -> Result<(), String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    let note = index
        .note(document)
        .ok_or_else(|| "created note is not indexed".to_owned())?;
    if note.path != expectation.expected_path
        || index.source(document) != Some(expectation.expected_source.as_str())
    {
        return Err(format!(
            "created note at {} with unexpected source",
            note.path
        ));
    }
    Ok(())
}

fn body_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: BodyExpectation = super::ui::decode(case)?;
    let body = mneme_notes::vault::templates::body(
        &expectation.template,
        format_named(&expectation.format)?,
    );
    if body != expectation.expected_body {
        return Err(format!("template body was {body:?}"));
    }
    Ok(())
}

fn unknown_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: FillExpectation = super::ui::decode(case)?;
    let filled = mneme_notes::vault::templates::fill(
        &expectation.template,
        &expectation.title,
        moment(&expectation.moment)?,
    );
    if filled.text != expectation.expected || filled.unknown != expectation.unknown {
        return Err(format!(
            "unknown variables yielded {:?} and {:?}",
            filled.text, filled.unknown
        ));
    }
    Ok(())
}

fn projection_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ProjectionExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    for note in [&expectation.template, &expectation.ordinary] {
        create_fixture_note(&vault, note)?;
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    require_projections(&index, &expectation)?;
    Ok(())
}

fn create_fixture_note(vault: &mneme_desktop::notes::Vault, note: &Note) -> Result<(), String> {
    vault
        .create_note_at_path(
            &note.path,
            mneme_desktop::notes::creation::AuthoredNote {
                title: &note.title,
                format: note_format(&note.path)?,
                source: &note.source,
            },
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn note_format(path: &str) -> Result<mneme_notes::Format, String> {
    format_named(if path.ends_with(".md") {
        "markdown"
    } else {
        "asciidoc"
    })
}

fn search_titles(
    index: &mneme_notes::vault::NoteIndex,
    query: &str,
) -> Result<Vec<String>, String> {
    let search = mneme_notes::search::run(index, query, 20).map_err(|error| error.reason())?;
    let titles: Vec<String> = search
        .hits
        .iter()
        .map(|hit| hit.note.title.clone())
        .collect();
    Ok(titles)
}

fn view_titles(index: &mneme_notes::vault::NoteIndex) -> Result<Vec<String>, String> {
    let view = mneme_notes::listing::query::parse("from: #daily\n")?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let titles: Vec<String> = shown
        .rows
        .iter()
        .map(|row| row.note.title.clone())
        .collect();
    Ok(titles)
}

fn graph_titles(index: &mneme_notes::vault::NoteIndex) -> Vec<String> {
    let graph =
        mneme_notes::listing::graph::whole(index, &mneme_notes::listing::graph::Lens::unfiltered());
    graph.nodes.iter().map(|node| node.title.clone()).collect()
}

fn require_projections(
    index: &mneme_notes::vault::NoteIndex,
    expectation: &ProjectionExpectation,
) -> Result<(), String> {
    let search = search_titles(index, &expectation.search)?;
    let view = view_titles(index)?;
    let graph = graph_titles(index);
    if search != expectation.expected_search
        || view != expectation.expected_view
        || graph != expectation.expected_graph
    {
        return Err(projection_failure(&search, &view, &graph));
    }
    if !template_excluded(index, &expectation.template.path)? {
        return Err(projection_failure(&search, &view, &graph));
    }
    Ok(())
}

fn projection_failure(search: &[String], view: &[String], graph: &[String]) -> String {
    format!("template projections were search {search:?}, view {view:?}, graph {graph:?}")
}

fn template_excluded(
    index: &mneme_notes::vault::NoteIndex,
    template_path: &str,
) -> Result<bool, String> {
    if !index.tags().iter().any(|(tag, _)| tag == "daily") {
        return Ok(false);
    }
    let template = index
        .at_path(template_path)
        .ok_or_else(|| "template path is not indexed".to_owned())?;
    if !index.is_template(template.document) {
        return Ok(false);
    }
    Ok(!index
        .unmerged()
        .iter()
        .any(|note| note.path == template_path))
}
