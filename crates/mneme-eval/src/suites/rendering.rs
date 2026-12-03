//! Acceptance suite for the rendered view: how a note splits into the parts
//! it edits one at a time, that rendering part by part shows what rendering
//! the whole note shows, and that a checklist box rendered in any part names
//! its own line of the note.
//!
//! Every case runs the production cores: the notes core's part splitter and
//! the desktop preview's whole-note and part-by-part parses.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PartsExpectation {
    format: String,
    source: String,
    /// Each part's first line and the line after its last, zero-based.
    parts: Vec<(usize, usize)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    format: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WholeExpectation {
    notes: Vec<Note>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskExpectation {
    format: String,
    source: String,
    /// The source line of each checklist box, in order.
    lines: Vec<usize>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "markdown-parts-keep-blocks-whole" | "asciidoc-parts-keep-blocks-whole" => parts_case(case),
        "parts-render-as-the-whole-note" => whole_case(case),
        "checklist-boxes-toggle-their-own-line" => task_case(case),
        other => Err(format!("unknown rendered view acceptance case {other}")),
    }
}

/// The rendered view's parts over the production cores.
pub fn parts(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/rendered", "rendered-editing", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

fn parts_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PartsExpectation = super::ui::decode(case)?;
    let format = format_named(&expectation.format)?;
    let found: Vec<(usize, usize)> =
        mneme_notes::editing::outline::parts(&expectation.source, format)
            .into_iter()
            .map(|lines| (lines.start, lines.end))
            .collect();
    if found != expectation.parts {
        return Err(format!("the note splits into {found:?}"));
    }
    Ok(())
}

fn whole_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: WholeExpectation = super::ui::decode(case)?;
    for (index, note) in expectation.notes.iter().enumerate() {
        let format = format_named(&note.format)?;
        let whole = mneme_desktop::preview::parse_in(format, &note.source);
        let rendered = mneme_desktop::preview::parse_parts(format, &note.source);
        if rendered.blocks != whole {
            return Err(format!(
                "note {index} renders {} blocks part by part and {} whole, or different ones",
                rendered.blocks.len(),
                whole.len()
            ));
        }
        let mut next = 0;
        for part in &rendered.parts {
            if part.blocks.start != next || part.blocks.end < part.blocks.start {
                return Err(format!(
                    "note {index}'s parts do not cover its blocks in order"
                ));
            }
            next = part.blocks.end;
        }
        if next != rendered.blocks.len() {
            return Err(format!("note {index}'s parts leave blocks out"));
        }
    }
    Ok(())
}

fn task_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TaskExpectation = super::ui::decode(case)?;
    let format = format_named(&expectation.format)?;
    let lines = task_lines(format, &expectation.source);
    if lines != expectation.lines {
        return Err(format!("the checklist boxes name lines {lines:?}"));
    }
    let source_lines: Vec<&str> = expectation.source.lines().collect();
    for line in &lines {
        if mneme_notes::editing::tasks::state(source_lines.get(*line).copied().unwrap_or_default())
            .is_none()
        {
            return Err(format!("line {line} is not a checklist item"));
        }
    }
    Ok(())
}

/// The source line of every checklist box in the rendered note.
fn task_lines(format: mneme_notes::Format, source: &str) -> Vec<usize> {
    mneme_desktop::preview::parse_parts(format, source)
        .blocks
        .iter()
        .filter_map(list_items)
        .flatten()
        .filter_map(|item| item.task.map(|task| task.line))
        .collect()
}

fn list_items(
    block: &mneme_desktop::preview::Block,
) -> Option<&[mneme_desktop::preview::ListItem]> {
    match block {
        mneme_desktop::preview::Block::List { items, .. } => Some(items.as_slice()),
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::Paragraph(_)
        | mneme_desktop::preview::Block::Code { .. }
        | mneme_desktop::preview::Block::Math { .. }
        | mneme_desktop::preview::Block::Diagram { .. }
        | mneme_desktop::preview::Block::Footnotes { .. }
        | mneme_desktop::preview::Block::Fallback { .. }
        | mneme_desktop::preview::Block::Quote(_)
        | mneme_desktop::preview::Block::Admonition { .. }
        | mneme_desktop::preview::Block::Image { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Embed { .. }
        | mneme_desktop::preview::Block::View { .. }
        | mneme_desktop::preview::Block::Query { .. }
        | mneme_desktop::preview::Block::Table { .. } => None,
    }
}
