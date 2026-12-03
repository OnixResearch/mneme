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
    let date_time = moment(&expectation.moment)?;
    let filled =
        mneme_notes::vault::templates::fill(&expectation.template, &expectation.title, date_time);
    if !filled.unknown.is_empty() || filled.text != expectation.expected_source {
        return Err(format!(
            "template filled as {:?} with {:?}",
            filled.text, filled.unknown
        ));
    }
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let document = vault
        .create_note_from_source(mneme_desktop::notes::AuthoredNote {
            title: &expectation.title,
            format: format_named(&expectation.format)?,
            source: &filled.text,
        })
        .map_err(|error| error.to_string())?;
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
        vault
            .create_note_at_path(
                &note.path,
                mneme_desktop::notes::AuthoredNote {
                    title: &note.title,
                    format: format_named(if note.path.ends_with(".md") {
                        "markdown"
                    } else {
                        "asciidoc"
                    })?,
                    source: &note.source,
                },
            )
            .map_err(|error| error.to_string())?;
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    let search = mneme_notes::search::run(&index, &expectation.search, 20)
        .map_err(|error| error.reason())?;
    let search_titles: Vec<String> = search
        .hits
        .iter()
        .map(|hit| hit.note.title.clone())
        .collect();
    let view = mneme_notes::listing::query::parse("from: #daily\n")?;
    let shown = mneme_notes::listing::query::run(&index, &view);
    let view_titles: Vec<String> = shown
        .rows
        .iter()
        .map(|row| row.note.title.clone())
        .collect();
    let graph = mneme_notes::listing::graph::whole(
        &index,
        &mneme_notes::listing::graph::Lens::unfiltered(),
    );
    let graph_titles: Vec<String> = graph.nodes.iter().map(|node| node.title.clone()).collect();
    if search_titles != expectation.expected_search
        || view_titles != expectation.expected_view
        || graph_titles != expectation.expected_graph
        || !index.tags().iter().any(|(tag, _)| tag == "daily")
        || !index.is_template(
            index
                .at_path(&expectation.template.path)
                .ok_or_else(|| "template path is not indexed".to_owned())?
                .document,
        )
        || index
            .unmerged()
            .iter()
            .any(|note| note.path == expectation.template.path)
    {
        return Err(format!(
            "template projections were search {search_titles:?}, view {view_titles:?}, graph {graph_titles:?}"
        ));
    }
    Ok(())
}
