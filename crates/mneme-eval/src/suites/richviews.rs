//! Acceptance cases for layouts, property formulas, relations and coverage.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LayoutCase {
    notes: Vec<Note>,
    formula_cells: Vec<String>,
    board_lanes: Vec<(String, Vec<String>)>,
    list_titles: Vec<String>,
    gallery_covers: Vec<(String, Option<String>)>,
    calendar_events: Vec<(String, String)>,
    tasks: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TypeCase {
    kind: String,
    value: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CoverageCase {
    notes: Vec<Note>,
    limit: usize,
    shown: usize,
    total: usize,
    incomplete: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "all-layouts-and-formulas-run-over-a-real-vault" => layouts(case),
        "declared-kind-refusal-includes-the-reason" => type_refusal(case),
        "relation-rollups-and-incomplete-views-report-coverage" => coverage(case),
        other => Err(format!("unknown view acceptance case {other}")),
    }
}

/// Every layout and computed column runs against a committed folderless vault.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/views", "richer-views", run_case)
}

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

fn layouts(case: &crate::cases::Case) -> Result<(), String> {
    let expected: LayoutCase = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expected.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    formula_table(&index, &expected.formula_cells)?;
    board_layout(&index, &expected.board_lanes)?;
    list_layout(&index, &expected.list_titles)?;
    gallery_layout(&index, &expected.gallery_covers)?;
    calendar_layout(&index, &expected.calendar_events)?;
    task_layout(&index, &expected.tasks)?;
    Ok(())
}

fn formula_table(index: &mneme_notes::vault::NoteIndex, expected: &[String]) -> Result<(), String> {
    let definition = r#"layout: table
from: all
where: status = active
formula: total = hours * rate + 1
formula: accepted = if(approved == true, hours * rate + 1, 0)
formula: label = concat(upper(owner), ":", lower(status))
formula: due_span = date_diff(due, "2026-05-20")
formula: max_points = max(points, 5)
rollup: children.count = points
rollup: children.sum = points
rollup: children.min = points
rollup: children.max = points
columns: total, accepted, label, due_span, max_points, children.count, children.sum, children.min, children.max
"#;
    let view = mneme_notes::listing::query::parse(definition)?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let row = shown
        .rows
        .iter()
        .find(|row| row.note.title == "Parent")
        .ok_or_else(|| "the table did not list Parent".to_owned())?;
    if row.cells != expected {
        return Err(format!("the formula and rollup cells are {:?}", row.cells));
    }
    Ok(())
}

fn board_layout(
    index: &mneme_notes::vault::NoteIndex,
    expected: &[(String, Vec<String>)],
) -> Result<(), String> {
    let view = mneme_notes::listing::query::parse(
        "layout: board\nfrom: all\ngroup: status\nlanes: active, done\ncolumns: points\n",
    )?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let lanes: Vec<(String, Vec<String>)> = shown
        .lanes
        .iter()
        .map(|lane| {
            (
                lane.value.clone(),
                lane.rows.iter().map(|row| row.note.title.clone()).collect(),
            )
        })
        .collect();
    if lanes != expected {
        return Err(format!("board lanes are {lanes:?}"));
    }
    Ok(())
}

fn list_layout(index: &mneme_notes::vault::NoteIndex, expected: &[String]) -> Result<(), String> {
    let view = mneme_notes::listing::query::parse(
        "layout: list\nfrom: all\ncolumns: status\nsort: title\n",
    )?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let titles: Vec<String> = shown
        .rows
        .iter()
        .map(|row| row.note.title.clone())
        .collect();
    if titles != expected {
        return Err(format!("list layout titles are {titles:?}"));
    }
    Ok(())
}

fn gallery_layout(
    index: &mneme_notes::vault::NoteIndex,
    expected: &[(String, Option<String>)],
) -> Result<(), String> {
    let view = mneme_notes::listing::query::parse(
        "layout: gallery\nfrom: all\ncover: cover\ncolumns: status\nsort: title\n",
    )?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let covers: Vec<(String, Option<String>)> = shown
        .rows
        .iter()
        .map(|row| (row.note.title.clone(), row.cover.clone()))
        .collect();
    if covers != expected {
        return Err(format!("gallery covers are {covers:?}"));
    }
    Ok(())
}

fn calendar_layout(
    index: &mneme_notes::vault::NoteIndex,
    expected: &[(String, String)],
) -> Result<(), String> {
    let view = mneme_notes::listing::query::parse(
        "layout: calendar\nfrom: all\ndate: due\nmonth: 2026-05\n",
    )?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let events: Vec<(String, String)> = shown
        .calendar
        .iter()
        .flat_map(|day| {
            day.rows.iter().filter_map(move |row| {
                day.date
                    .as_ref()
                    .map(|date| (row.note.title.clone(), date.clone()))
            })
        })
        .collect();
    if events != expected || shown.calendar.len() != 35 {
        return Err(format!(
            "calendar events are {events:?} in {} cells",
            shown.calendar.len()
        ));
    }
    Ok(())
}

fn task_layout(
    index: &mneme_notes::vault::NoteIndex,
    expected: &[(String, String)],
) -> Result<(), String> {
    let view = mneme_notes::listing::query::parse("layout: tasks\nfrom: all\n")?;
    let shown = mneme_notes::listing::query::run(index, &view);
    let tasks: Vec<(String, String)> = shown
        .tasks
        .iter()
        .map(|row| (row.note.title.clone(), row.item.text.clone()))
        .collect();
    if tasks != expected {
        return Err(format!("task layout rows are {tasks:?}"));
    }
    Ok(())
}

fn type_refusal(case: &crate::cases::Case) -> Result<(), String> {
    let expected: TypeCase = super::ui::decode(case)?;
    let kind = match expected.kind.as_str() {
        "text" => mneme_notes::vault::properties::Kind::Text,
        "number" => mneme_notes::vault::properties::Kind::Number,
        "date" => mneme_notes::vault::properties::Kind::Date,
        "checkbox" => mneme_notes::vault::properties::Kind::Checkbox,
        "list" => mneme_notes::vault::properties::Kind::List,
        "link" => mneme_notes::vault::properties::Kind::Link,
        other => return Err(format!("unknown declared type {other}")),
    };
    let refusal = match mneme_notes::vault::properties::validate(&expected.value, kind) {
        Ok(()) => return Err("the invalid value was accepted".to_owned()),
        Err(reason) => reason,
    };
    if refusal != expected.reason {
        return Err(format!("the type refusal said {refusal:?}"));
    }
    Ok(())
}

fn coverage(case: &crate::cases::Case) -> Result<(), String> {
    let expected: CoverageCase = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expected.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let definition = format!("layout: list\nfrom: all\nlimit: {}\n", expected.limit);
    let view = mneme_notes::listing::query::parse(&definition)?;
    let shown = mneme_notes::listing::query::run(&index, &view);
    let incomplete = shown
        .incomplete
        .as_deref()
        .ok_or_else(|| "the limited view did not report incomplete coverage".to_owned())?;
    if shown.rows.len() != expected.shown
        || shown.total != expected.total
        || incomplete != expected.incomplete
    {
        return Err(format!(
            "the view has {} of {} rows and reports {incomplete:?}",
            shown.rows.len(),
            shown.total
        ));
    }
    Ok(())
}
