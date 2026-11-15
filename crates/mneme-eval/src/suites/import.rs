//! Acceptance suite for importing synthetic Logseq graphs and Notion exports.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GraphExpectation {
    source_directory: String,
    kind: String,
    paths: Vec<String>,
    links: Vec<LinkExpectation>,
    properties: Vec<PropertyExpectation>,
    tags: Vec<TagExpectation>,
    report_contains: Vec<String>,
    view: Option<ViewExpectation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkExpectation {
    source: String,
    target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PropertyExpectation {
    path: String,
    name: String,
    value: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TagExpectation {
    path: String,
    tag: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ViewExpectation {
    path: String,
    rows: usize,
}

fn run_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation: GraphExpectation = super::ui::decode(case)?;
    let kind = match expectation.kind.as_str() {
        "logseq" => mneme_notes::vault::imports::SourceKind::Logseq,
        "notion" => mneme_notes::vault::imports::SourceKind::Notion,
        other => return Err(format!("unknown import source {other:?}")),
    };
    let source = crate::suites::checked_path(root, &expectation.source_directory)?;
    let (_temp, _workspace, vault) = super::ui::fresh_vault()?;
    let report_document = vault
        .ingest_graph(kind, &source)
        .map_err(|error| format!("import failed: {error}"))?;
    let index = vault.index().map_err(|error| error.to_string())?;
    check_paths(&index, &expectation.paths)?;
    check_links(&index, &expectation.links)?;
    check_properties(&index, &expectation.properties)?;
    check_tags(&index, &expectation.tags)?;
    let report = report_source(&vault, report_document)?;
    check_report(&report, &expectation.report_contains)?;
    if let Some(view) = expectation.view {
        check_view(&index, &view)?;
    }
    Ok(())
}

fn check_paths(index: &mneme_notes::vault::NoteIndex, paths: &[String]) -> Result<(), String> {
    for path in paths {
        if index.at_path(path).is_none() {
            return Err(format!("imported note is missing at {path}"));
        }
    }
    Ok(())
}

fn check_links(
    index: &mneme_notes::vault::NoteIndex,
    links: &[LinkExpectation],
) -> Result<(), String> {
    for expected in links {
        let note = index
            .at_path(&expected.source)
            .ok_or_else(|| format!("link source is missing at {}", expected.source))?;
        let report = index
            .links(note.document)
            .ok_or_else(|| format!("link report is missing for {}", expected.source))?;
        if !report
            .outgoing
            .iter()
            .any(|link| link.target == expected.target && link.resolved.is_some())
        {
            return Err(format!(
                "{} has no resolved link to {}",
                expected.source, expected.target
            ));
        }
    }
    Ok(())
}

fn check_properties(
    index: &mneme_notes::vault::NoteIndex,
    properties: &[PropertyExpectation],
) -> Result<(), String> {
    for expected in properties {
        let note = index
            .at_path(&expected.path)
            .ok_or_else(|| format!("property note is missing at {}", expected.path))?;
        let property = mneme_notes::vault::properties::value_of(
            index.properties(note.document),
            &expected.name,
        )
        .ok_or_else(|| format!("{} has no property {}", expected.path, expected.name))?;
        if property.value != expected.value {
            return Err(format!(
                "{} property {} is {:?}, expected {:?}",
                expected.path, expected.name, property.value, expected.value
            ));
        }
    }
    Ok(())
}

fn check_tags(
    index: &mneme_notes::vault::NoteIndex,
    tags: &[TagExpectation],
) -> Result<(), String> {
    for expected in tags {
        let note = index
            .at_path(&expected.path)
            .ok_or_else(|| format!("tagged note is missing at {}", expected.path))?;
        if !index
            .note_tags(note.document)
            .iter()
            .any(|tag| tag == &expected.tag)
        {
            return Err(format!("{} has no tag #{}", expected.path, expected.tag));
        }
    }
    Ok(())
}

fn report_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<String, String> {
    let catalog = vault.catalog().map_err(|error| error.to_string())?;
    let note = catalog
        .notes
        .iter()
        .find(|note| note.document == document)
        .ok_or_else(|| "the import report note is absent from the catalog".to_owned())?;
    match &note.text {
        mneme_notes::ports::NoteText::Text(source) => Ok(source.clone()),
        mneme_notes::ports::NoteText::Unavailable(reason) => {
            Err(format!("the report note is unreadable: {reason}"))
        }
    }
}

fn check_report(source: &str, phrases: &[String]) -> Result<(), String> {
    for phrase in phrases {
        if !source.contains(phrase) {
            return Err(format!("import report does not list {phrase:?}"));
        }
    }
    Ok(())
}

fn check_view(
    index: &mneme_notes::vault::NoteIndex,
    expected: &ViewExpectation,
) -> Result<(), String> {
    let note = index
        .at_path(&expected.path)
        .ok_or_else(|| format!("database view is missing at {}", expected.path))?;
    let source = note_source(index, note.document)?;
    let definition = source
        .split_once("```mneme-view\n")
        .and_then(|(_, rest)| rest.split_once("\n```"))
        .map(|(definition, _)| definition)
        .ok_or_else(|| "database note has no mneme-view block".to_owned())?;
    let view = mneme_notes::listing::query::parse(definition)?;
    let shown = mneme_notes::listing::query::run(index, &view);
    if shown.rows.len() != expected.rows {
        return Err(format!(
            "database view shows {} rows, expected {}",
            shown.rows.len(),
            expected.rows
        ));
    }
    Ok(())
}

fn note_source(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
) -> Result<String, String> {
    index
        .source(document)
        .map(str::to_owned)
        .ok_or_else(|| format!("note {document} is absent from the index"))
}

/// Production filesystem import, property/link checks, and retained report evidence.
pub fn execute(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/import", "graph-import", |case| {
        run_case(root, case)
    })
}
