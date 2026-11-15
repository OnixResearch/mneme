//! Acceptance cases for task parsing, vault views, cross-note commits and agendas.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskExpectation {
    line: usize,
    text: String,
    is_done: bool,
    due: Option<String>,
    scheduled: Option<String>,
    start: Option<String>,
    done: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskSet {
    format: String,
    source: String,
    items: Vec<TaskExpectation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CodeBlocks {
    markdown: TaskSet,
    asciidoc: TaskSet,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    source: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListedTask {
    note: String,
    text: String,
    is_done: bool,
    due: Option<String>,
    scheduled: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Listing {
    notes: Vec<Note>,
    view: String,
    tasks: Vec<ListedTask>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Toggle {
    notes: Vec<Note>,
    view: String,
    target: String,
    text: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Refusal {
    notes: Vec<Note>,
    view: String,
    target: String,
    text: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Group {
    label: String,
    tasks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Agenda {
    notes: Vec<Note>,
    view: String,
    today: String,
    groups: Vec<Group>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "date-parsing" => date_parsing(case),
        "code-blocks-are-ignored" => code_blocks(case),
        "view-lists-tasks-from-a-real-vault" => listing(case),
        "ticking-another-note-commits" => toggle(case),
        "a-draft-refuses-a-task-toggle" => refusal(case),
        "agenda-groups-against-a-fixed-today" => agenda(case),
        other => Err(format!("unknown vault task case {other}")),
    }
}

/// Task views, their editor-safe source parser and vault commit path.
pub fn run_suite(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/tasks", "vault-tasks", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

fn observed(set: &TaskSet) -> Result<Vec<TaskExpectation>, String> {
    Ok(
        mneme_notes::editing::tasks::items(&set.source, format_named(&set.format)?)
            .into_iter()
            .map(|item| TaskExpectation {
                line: item.line,
                text: item.text,
                is_done: item.is_done,
                due: item.due,
                scheduled: item.scheduled,
                start: item.start,
                done: item.done,
            })
            .collect(),
    )
}

fn date_parsing(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TaskSet = super::ui::decode(case)?;
    let found = observed(&expectation)?;
    if found.len() != expectation.items.len() {
        return Err(format!(
            "parsed {} tasks instead of {}",
            found.len(),
            expectation.items.len()
        ));
    }
    for (found, wanted) in found.iter().zip(&expectation.items) {
        if found.line != wanted.line
            || found.text != wanted.text
            || found.is_done != wanted.is_done
            || found.due != wanted.due
            || found.scheduled != wanted.scheduled
            || found.start != wanted.start
            || found.done != wanted.done
        {
            return Err(format!("task at line {} parsed as {found:?}", wanted.line));
        }
    }
    Ok(())
}

fn code_blocks(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: CodeBlocks = super::ui::decode(case)?;
    for set in [&expectation.markdown, &expectation.asciidoc] {
        let found = observed(set)?;
        if found.len() != set.items.len()
            || found.iter().zip(&set.items).any(|(found, wanted)| {
                found.line != wanted.line
                    || found.text != wanted.text
                    || found.is_done != wanted.is_done
            })
        {
            return Err(format!(
                "{} tasks parsed from source {:?}",
                found.len(),
                set.format
            ));
        }
    }
    Ok(())
}

/// A fresh vault holding Markdown notes and their identities by title.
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
    let mut documents = Vec::with_capacity(notes.len());
    for note in notes {
        let document = vault
            .create_note(&note.title, mneme_notes::Format::Markdown)
            .map_err(|error| error.to_string())?;
        super::ui::save_note(&vault, document, &note.source)?;
        documents.push((note.title.clone(), document));
    }
    Ok((temp, vault, documents.into_iter().collect()))
}

fn listing(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Listing = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let view = mneme_notes::listing::query::parse(&expectation.view)?;
    let shown = mneme_notes::listing::query::run(&index, &view);
    let found: Vec<ListedTask> = shown
        .tasks
        .iter()
        .map(|row| ListedTask {
            note: row.note.title.clone(),
            text: row.item.text.clone(),
            is_done: row.item.is_done,
            due: row.item.due.clone(),
            scheduled: row.item.scheduled.clone(),
        })
        .collect();
    if found != expectation.tasks {
        return Err(format!("the real vault task view shows {found:?}"));
    }
    Ok(())
}

fn selected_task(
    vault: &mneme_desktop::notes::Vault,
    view_text: &str,
    target: &str,
    text: &str,
) -> Result<mneme_notes::listing::query::TaskRow, String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    let view = mneme_notes::listing::query::parse(view_text)?;
    mneme_notes::listing::query::run(&index, &view)
        .tasks
        .into_iter()
        .find(|row| row.note.title == target && row.item.text == text)
        .ok_or_else(|| format!("the view did not list {text:?} from {target:?}"))
}

fn toggle(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Toggle = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expectation.notes)?;
    let task = selected_task(
        &vault,
        &expectation.view,
        &expectation.target,
        &expectation.text,
    )?;
    vault
        .toggle_task(task.note.document, &task.item)
        .map_err(|error| error.to_string())?;
    let source = vault
        .open_note(task.note.document)
        .map_err(|error| error.to_string())?
        .state()
        .source
        .clone();
    if source != expectation.expected_source {
        return Err(format!("the task toggle committed {source:?}"));
    }
    Ok(())
}

fn refusal(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Refusal = super::ui::decode(case)?;
    let (_temp, vault, documents) = vault_with(&expectation.notes)?;
    let task = selected_task(
        &vault,
        &expectation.view,
        &expectation.target,
        &expectation.text,
    )?;
    let mut controller = vault
        .open_note(task.note.document)
        .map_err(|error| error.to_string())?;
    let draft = controller.draft_source().to_owned();
    controller
        .set_draft(format!("{draft}\nUnsaved edit.\n"))
        .map_err(|error| error.to_string())?;
    let error = vault
        .toggle_task(task.note.document, &task.item)
        .err()
        .ok_or_else(|| "a task toggle replaced the note's unsaved draft".to_owned())?;
    if !error.to_string().contains("unsaved changes") {
        return Err(format!("the draft refusal gave {error}"));
    }
    let document = documents
        .get(&expectation.target)
        .copied()
        .ok_or_else(|| format!("no note titled {}", expectation.target))?;
    let source = vault
        .open_note(document)
        .map_err(|error| error.to_string())?
        .state()
        .source
        .clone();
    if source != expectation.expected_source {
        return Err(format!("refusing the task toggle changed {source:?}"));
    }
    Ok(())
}

fn agenda(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Agenda = super::ui::decode(case)?;
    let (_temp, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let view = mneme_notes::listing::query::parse(&expectation.view)?;
    let shown = mneme_notes::listing::query::run(&index, &view);
    let groups = mneme_notes::listing::query::agenda(&shown.tasks, &expectation.today)?;
    let found: Vec<(String, Vec<String>)> = groups
        .into_iter()
        .map(|group| {
            (
                group.kind.label().to_owned(),
                group.items.into_iter().map(|row| row.item.text).collect(),
            )
        })
        .collect();
    let wanted: Vec<(String, Vec<String>)> = expectation
        .groups
        .into_iter()
        .map(|group| (group.label, group.tasks))
        .collect();
    if found != wanted {
        return Err(format!("the agenda groups tasks as {found:?}"));
    }
    Ok(())
}
