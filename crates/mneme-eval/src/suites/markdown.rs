//! Acceptance suite for Markdown notes: the format a path chooses, titles and
//! literal lines through the engine, wiki links, highlighting, the reading
//! view, checklist toggles, renames that keep the format, and the format new
//! notes default to.
//!
//! Every case runs the production code: the format rule and scanners from
//! `mneme_notes`, the desktop vault and note controller over a real workspace,
//! and the desktop reading view.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PathFormat {
    path: String,
    format: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatExpectation {
    paths: Vec<PathFormat>,
    title: String,
    /// The path and first source of a new note, per format label.
    created: Vec<CreatedNote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatedNote {
    format: String,
    path: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TitleExpectation {
    /// Each working file imported without a title, and the title it gets.
    files: Vec<TitledFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TitledFile {
    path: String,
    source: String,
    indexed_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkExpectation {
    titles: Vec<String>,
    source: String,
    /// Each outgoing link: its target and the title it resolves to, if any.
    links: Vec<(String, Option<String>)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HighlightExpectation {
    source: String,
    lines: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewExpectation {
    source: String,
    blocks: Vec<String>,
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
struct RenameExpectation {
    title: String,
    refused_path: String,
    accepted_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MajorityExpectation {
    markdown_titles: Vec<String>,
    asciidoc_titles: Vec<String>,
    preferred: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "the-path-extension-chooses-the-format" => format_case(case),
        "the-engine-titles-notes-and-keeps-literal-lines" => title_case(case),
        "wiki-links-follow-the-note-syntax" => links_case(case),
        "highlighting-labels-constructs" => highlight_case(case),
        "the-reading-view-renders-blocks" => preview_case(case),
        "checklist-toggle-commits-only-the-box" => checklist_case(case),
        "rename-keeps-the-note-format" => rename_case(case),
        "new-notes-follow-the-majority-format" => majority_case(case),
        other => Err(format!("unknown Markdown acceptance case {other}")),
    }
}

/// Markdown notes over the production format rule, vault and reading view.
pub fn notes(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/markdown", "markdown-notes", run_case)
}

/// The format a fixture label names.
fn format_named(label: &str) -> Result<mneme_notes::Format, String> {
    mneme_notes::Format::ALL
        .into_iter()
        .find(|format| format.label() == label)
        .ok_or_else(|| format!("unknown format {label}"))
}

fn format_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: FormatExpectation = super::ui::decode(case)?;
    for row in &expectation.paths {
        let format = mneme_notes::Format::of_path(&row.path);
        if format.label() != row.format {
            return Err(format!("{} reads as {}", row.path, format.label()));
        }
    }
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    for created in &expectation.created {
        let format = format_named(&created.format)?;
        let note = vault
            .create_note(&expectation.title, format)
            .map_err(|error| error.to_string())?;
        let controller = vault.open_note(note).map_err(|error| error.to_string())?;
        let state = controller.state();
        if state.path != created.path || state.source != created.source {
            return Err(format!(
                "a new {} note is {} with {:?}",
                format.label(),
                state.path,
                state.source
            ));
        }
    }
    Ok(())
}

fn title_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TitleExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    for file in &expectation.files {
        let note = import_untitled(&root, &file.path, &file.source)?;
        let index = vault.index().map_err(|error| error.to_string())?;
        let title = index.note(note).map(|summary| summary.title.clone());
        if title.as_deref() != Some(file.indexed_title.as_str()) {
            return Err(format!("{} is titled {title:?}", file.path));
        }
        let committed = vault
            .open_note(note)
            .map_err(|error| error.to_string())?
            .state()
            .source
            .clone();
        if committed != file.source {
            return Err(format!("the engine committed {committed:?}"));
        }
    }
    Ok(())
}

/// Import a working file without a title, as a file written outside Mneme
/// arrives, and return its note.
fn import_untitled(
    root: &std::path::Path,
    path: &str,
    source: &str,
) -> Result<mneme_core::RecordId, String> {
    mneme_store::payload::publish_working_file(root, path, source.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut workspace = super::ui::open_workspace(root)?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let imported = mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-eval".to_owned(),
            scope: super::ui::scope()?,
            base_revision: base,
            idempotency_key: format!("untitled-{path}"),
            document_id: None,
            path: path.to_owned(),
            title: None,
            policy: super::ui::document_policy(),
            render_config: super::ui::render_config(),
        })
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(imported.document_id)
}

fn links_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: LinkExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let titles = expectation
        .titles
        .iter()
        .map(|title| {
            vault
                .create_note(title, mneme_notes::Format::AsciiDoc)
                .map(|note| (note, title.clone()))
                .map_err(|error| error.to_string())
        })
        .collect::<Result<std::collections::BTreeMap<_, _>, String>>()?;
    let source_note = vault
        .create_note("Linking note", mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    super::ui::save_note(&vault, source_note, &expectation.source)?;
    let links = vault
        .links_for(source_note)
        .map_err(|error| error.to_string())?;
    let observed: Vec<(String, Option<String>)> = links
        .outgoing
        .iter()
        .map(|link| {
            let title = link.resolved.and_then(|note| titles.get(&note).cloned());
            (link.target.clone(), title)
        })
        .collect();
    if observed != expectation.links {
        return Err(format!("the note links {observed:?}"));
    }
    Ok(())
}

fn highlight_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: HighlightExpectation = super::ui::decode(case)?;
    let mut state =
        mneme_notes::editing::highlight::LineState::start(mneme_notes::Format::Markdown);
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

/// A short name for each reading block kind.
fn block_name(block: &mneme_desktop::preview::Block) -> String {
    match block {
        mneme_desktop::preview::Block::Heading { level, .. } => format!("heading{level}"),
        mneme_desktop::preview::Block::Paragraph(_) => "paragraph".to_owned(),
        mneme_desktop::preview::Block::List { kind, items } => {
            let tasks = items.iter().filter(|item| item.task.is_some()).count();
            format!("{kind:?}:{}:tasks{tasks}", items.len()).to_lowercase()
        }
        mneme_desktop::preview::Block::Code { language, .. } => {
            format!("code:{}", language.as_deref().unwrap_or_default())
        }
        mneme_desktop::preview::Block::Math { .. } => "math".to_owned(),
        mneme_desktop::preview::Block::Diagram { .. } => "diagram".to_owned(),
        mneme_desktop::preview::Block::Footnotes { .. } => "footnotes".to_owned(),
        mneme_desktop::preview::Block::Fallback { .. } => "fallback".to_owned(),
        mneme_desktop::preview::Block::Quote(_) => "quote".to_owned(),
        mneme_desktop::preview::Block::Admonition { kind, .. } => {
            format!("admonition:{}", kind.label().to_lowercase())
        }
        mneme_desktop::preview::Block::Image { pin, .. } => {
            format!(
                "image:{}",
                if pin.is_some() { "pinned" } else { "unpinned" }
            )
        }
        mneme_desktop::preview::Block::Rule => "rule".to_owned(),
        mneme_desktop::preview::Block::Embed { target } => format!("embed:{target}"),
        mneme_desktop::preview::Block::View { .. } => "view".to_owned(),
        mneme_desktop::preview::Block::Query { .. } => "query".to_owned(),
        mneme_desktop::preview::Block::Table { header, rows, .. } => {
            format!("table:{}x{}", usize::from(header.is_some()), rows.len())
        }
    }
}

fn preview_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PreviewExpectation = super::ui::decode(case)?;
    let blocks: Vec<String> =
        mneme_desktop::preview::parse_in(mneme_notes::Format::Markdown, &expectation.source)
            .iter()
            .map(block_name)
            .collect();
    if blocks != expectation.blocks {
        return Err(format!("the reading view shows {blocks:?}"));
    }
    let as_asciidoc: Vec<String> =
        mneme_desktop::preview::parse_in(mneme_notes::Format::AsciiDoc, &expectation.source)
            .iter()
            .map(block_name)
            .collect();
    if as_asciidoc == blocks {
        return Err("the source reads the same as AsciiDoc, so it proves nothing".to_owned());
    }
    Ok(())
}

fn checklist_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ChecklistExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let note = vault
        .create_note(&expectation.title, mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    super::ui::save_note(&vault, note, &expectation.source)?;
    let tasks = |source: &str| -> Vec<(usize, bool)> {
        mneme_desktop::preview::parse_in(mneme_notes::Format::Markdown, source)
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
    if !tasks(&expectation.source).contains(&(expectation.line, false)) {
        return Err(format!(
            "the reading view shows checklist items {:?}",
            tasks(&expectation.source)
        ));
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

fn rename_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let note = vault
        .create_note(&expectation.title, mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    refuse_format_change(&vault, note, &expectation)?;
    vault
        .rename_note(
            note,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.title,
                path: &expectation.accepted_path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_renamed_path(&vault, note, &expectation.accepted_path)
}

fn refuse_format_change(
    vault: &mneme_desktop::notes::Vault,
    note: mneme_core::RecordId,
    expectation: &RenameExpectation,
) -> Result<(), String> {
    if vault
        .rename_note(
            note,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.title,
                path: &expectation.refused_path,
            },
        )
        .is_ok()
    {
        return Err(format!(
            "renaming to {} changed the note's format",
            expectation.refused_path
        ));
    }
    Ok(())
}

fn verify_renamed_path(
    vault: &mneme_desktop::notes::Vault,
    note: mneme_core::RecordId,
    expected: &str,
) -> Result<(), String> {
    let path = vault
        .open_note(note)
        .map_err(|error| error.to_string())?
        .state()
        .path
        .clone();
    if path != expected {
        return Err(format!("the renamed note is at {path}"));
    }
    Ok(())
}

fn majority_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MajorityExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let groups = [
        (&expectation.markdown_titles, mneme_notes::Format::Markdown),
        (&expectation.asciidoc_titles, mneme_notes::Format::AsciiDoc),
    ];
    for (titles, format) in groups {
        for title in titles {
            vault
                .create_note(title, format)
                .map_err(|error| error.to_string())?;
        }
    }
    let preferred = vault
        .index()
        .map_err(|error| error.to_string())?
        .preferred_format();
    if preferred.label() != expectation.preferred {
        return Err(format!("new notes default to {}", preferred.label()));
    }
    Ok(())
}
