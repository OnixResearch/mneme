//! Acceptance suite for the editor essentials: undo and redo, find and
//! replace, AsciiDoc highlighting, `[[` link completion over a real vault,
//! the autosave policy, checklist toggles and table previews.
//!
//! The pure decisions come from `mneme_notes::editing`; the vault, the note
//! controller and the preview parser are the production ones.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UndoExpectation {
    typed: String,
    /// The source after each undo, newest first.
    after_undo: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FindExpectation {
    source: String,
    query: String,
    replacement: String,
    ignoring_case: usize,
    matching_case: usize,
    replaced: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HighlightExpectation {
    source: String,
    /// The categories of each line's spans, in order.
    lines: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompletionExpectation {
    titles: Vec<String>,
    line: String,
    prefix: String,
    candidates: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AutosaveCase {
    has_draft: bool,
    idle_millis: u64,
    is_command_running: bool,
    is_unavailable: bool,
    is_stale: bool,
    has_failed: bool,
    decision: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AutosaveExpectation {
    cases: Vec<AutosaveCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChecklistExpectation {
    title: String,
    source: String,
    line: usize,
    toggled: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TableExpectation {
    source: String,
    header: Option<Vec<String>>,
    rows: Vec<Vec<String>>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "undo-groups-words-and-restores-exact-text" => undo_case(case),
        "find-counts-and-replaces-by-case" => find_case(case),
        "highlight-labels-asciidoc-constructs" => highlight_case(case),
        "link-completion-uses-the-vault-index" => completion_case(case),
        "autosave-waits-for-a-pause-and-holds" => autosave_case(case),
        "checklist-toggle-commits-only-the-box" => checklist_case(case),
        "tables-preview-with-headers" => table_case(case),
        other => Err(format!("unknown editor acceptance case {other}")),
    }
}

/// The editor essentials over the pure core, the production vault and preview.
pub fn essentials(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/editor", "note-editing", run_case)
}

fn undo_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: UndoExpectation = super::ui::decode(case)?;
    let mut stack = mneme_notes::editing::undo::Stack::new();
    let mut source = String::new();
    let caret = |source: &str| mneme_notes::editing::Caret {
        line: 0,
        column: source.len(),
    };
    for character in expectation.typed.chars() {
        let before = mneme_notes::editing::undo::Snapshot {
            source: source.clone(),
            caret: caret(&source),
        };
        let from = caret(&source);
        source.push(character);
        let edit = mneme_notes::editing::undo::Edit::Type {
            is_word: character.is_alphanumeric(),
        };
        stack = stack.record(edit, from, caret(&source), || before);
    }
    let mut current = mneme_notes::editing::undo::Snapshot {
        caret: caret(&source),
        source,
    };
    for expected in &expectation.after_undo {
        let stepped = stack
            .undo(current.clone())
            .map_err(|_| format!("undo stopped before {expected:?}"))?;
        if stepped.restored.source != *expected {
            return Err(format!(
                "undo restored {:?} instead of {expected:?}",
                stepped.restored.source
            ));
        }
        current = stepped.restored;
        stack = stepped.stack;
    }
    if stack.can_undo() {
        return Err("the history holds more steps than were typed".to_owned());
    }
    while let Ok(stepped) = stack.clone().redo(current.clone()) {
        current = stepped.restored;
        stack = stepped.stack;
    }
    if current.source != expectation.typed {
        return Err(format!("redo ended at {:?}", current.source));
    }
    Ok(())
}

fn find_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: FindExpectation = super::ui::decode(case)?;
    let count = |case_mode| {
        mneme_notes::editing::find::matches(&expectation.source, &expectation.query, case_mode)
            .map(|matches| matches.found.len())
            .map_err(|refusal| refusal.reason())
    };
    let ignoring = count(mneme_notes::editing::find::Case::Ignored)?;
    let matching = count(mneme_notes::editing::find::Case::Matched)?;
    if (ignoring, matching) != (expectation.ignoring_case, expectation.matching_case) {
        return Err(format!(
            "found {ignoring} ignoring case and {matching} matching case"
        ));
    }
    let (replaced, count) = mneme_notes::editing::find::replace_all(
        &expectation.source,
        &expectation.query,
        &expectation.replacement,
        mneme_notes::editing::find::Case::Ignored,
    )
    .map_err(|refusal| refusal.reason())?;
    if replaced != expectation.replaced || count != expectation.ignoring_case {
        return Err(format!("replacing gave {count} changes: {replaced:?}"));
    }
    let refused = mneme_notes::editing::find::matches(
        "text",
        "a\nb",
        mneme_notes::editing::find::Case::Ignored,
    );
    if refused != Err(mneme_notes::editing::find::Refusal::Multiline) {
        return Err("a query across lines was not refused".to_owned());
    }
    Ok(())
}

fn highlight_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: HighlightExpectation = super::ui::decode(case)?;
    let mut state =
        mneme_notes::editing::highlight::LineState::start(mneme_notes::Format::AsciiDoc);
    let mut observed = Vec::with_capacity(expectation.lines.len());
    for line in expectation.source.lines() {
        let (spans, next) = mneme_notes::editing::highlight::scan(state, line);
        state = next;
        observed.push(
            spans
                .iter()
                .map(|span| format!("{:?}", span.category))
                .collect::<Vec<_>>(),
        );
    }
    if observed != expectation.lines {
        return Err(format!("highlighted {observed:?}"));
    }
    Ok(())
}

fn completion_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: CompletionExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    for title in &expectation.titles {
        vault
            .create_note(title, mneme_notes::Format::AsciiDoc)
            .map_err(|error| format!("cannot create {title}: {error}"))?;
    }
    let caret = mneme_notes::editing::Caret {
        line: 0,
        column: expectation.line.len(),
    };
    let context = mneme_notes::editing::completion::context(&expectation.line, caret)
        .ok_or_else(|| "the open link was not a completion context".to_owned())?;
    if context.prefix != expectation.prefix {
        return Err(format!("the completion prefix is {:?}", context.prefix));
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    let candidates: Vec<String> =
        mneme_notes::editing::completion::candidates(&index, &context.prefix)
            .into_iter()
            .map(|candidate| candidate.title)
            .collect();
    if candidates != expectation.candidates {
        return Err(format!("completion offered {candidates:?}"));
    }
    Ok(())
}

fn autosave_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: AutosaveExpectation = super::ui::decode(case)?;
    for (index, row) in expectation.cases.iter().enumerate() {
        let decision =
            mneme_notes::editing::autosave::decide(mneme_notes::editing::autosave::Facts {
                has_draft: row.has_draft,
                idle_millis: row.idle_millis,
                is_command_running: row.is_command_running,
                is_unavailable: row.is_unavailable,
                is_stale: row.is_stale,
                has_failed: row.has_failed,
            });
        let name = match decision {
            mneme_notes::editing::autosave::Decision::Save => "save".to_owned(),
            mneme_notes::editing::autosave::Decision::Wait => "wait".to_owned(),
            mneme_notes::editing::autosave::Decision::Hold(hold) => {
                format!("hold:{hold:?}").to_lowercase()
            }
        };
        if name != row.decision {
            return Err(format!("autosave case {index} decided {name}"));
        }
    }
    Ok(())
}

fn checklist_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ChecklistExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let note = vault
        .create_note(&expectation.title, mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    super::ui::save_note(&vault, note, &expectation.source)?;
    let tasks = |source: &str| -> Vec<(usize, bool)> {
        mneme_desktop::preview::parse(source)
            .iter()
            .filter_map(|block| {
                if let mneme_desktop::preview::Block::List { items, .. } = block {
                    Some(items)
                } else {
                    None
                }
            })
            .flatten()
            .filter_map(|item| item.task.map(|task| (task.line, task.is_done)))
            .collect()
    };
    let before = tasks(&expectation.source);
    if !before.contains(&(expectation.line, false)) {
        return Err(format!("the preview shows checklist items {before:?}"));
    }
    let toggled = mneme_notes::editing::tasks::toggle(&expectation.source, expectation.line)
        .ok_or_else(|| "the line is not a checklist item".to_owned())?;
    if toggled != expectation.toggled {
        return Err(format!("toggling gave {toggled:?}"));
    }
    super::ui::save_note(&vault, note, &toggled)?;
    let committed = vault
        .open_note(note)
        .map_err(|error| error.to_string())?
        .state()
        .source
        .clone();
    let changed_bytes = committed
        .bytes()
        .zip(expectation.source.bytes())
        .filter(|(left, right)| left != right)
        .count();
    if committed != expectation.toggled || changed_bytes != 1 {
        return Err(format!(
            "the committed source changed {changed_bytes} bytes"
        ));
    }
    if !tasks(&committed).contains(&(expectation.line, true)) {
        return Err("the committed checklist item is not done".to_owned());
    }
    Ok(())
}

fn table_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TableExpectation = super::ui::decode(case)?;
    let text = |cells: &[Vec<mneme_desktop::preview::Span>]| -> Vec<String> {
        cells
            .iter()
            .map(|cell| {
                cell.iter()
                    .map(|span| match span {
                        mneme_desktop::preview::Span::Text(text)
                        | mneme_desktop::preview::Span::Strong(text)
                        | mneme_desktop::preview::Span::Emphasis(text)
                        | mneme_desktop::preview::Span::Code(text) => text.clone(),
                        mneme_desktop::preview::Span::Link { label, .. } => label.clone(),
                        mneme_desktop::preview::Span::Math { source, .. }
                        | mneme_desktop::preview::Span::FootnoteReference { source, .. } => {
                            source.clone()
                        }
                        mneme_desktop::preview::Span::LineBreak => " ".to_owned(),
                    })
                    .collect()
            })
            .collect()
    };
    let table = mneme_desktop::preview::parse(&expectation.source)
        .into_iter()
        .find_map(|block| {
            if let mneme_desktop::preview::Block::Table { header, rows, .. } = block {
                Some((header, rows))
            } else {
                None
            }
        })
        .ok_or_else(|| "the source rendered no table".to_owned())?;
    let header = table.0.as_deref().map(text);
    let rows: Vec<Vec<String>> = table.1.iter().map(|row| text(row)).collect();
    if header != expectation.header || rows != expectation.rows {
        return Err(format!("the table rendered {header:?} over {rows:?}"));
    }
    Ok(())
}
