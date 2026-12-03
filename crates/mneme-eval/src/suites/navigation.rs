//! Acceptance suite for note navigation: renames that point every link at the
//! new title in one revision, deletion that forgets a note, the quick
//! switcher's ranking, back, forward and tabs, the folder view, tags, the
//! outline with heading links, and embeds.
//!
//! Each case runs production code: the desktop vault over a real workspace,
//! the `mneme_notes` listing and linking cores, and the desktop's Markdown
//! preview and embed resolution.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    /// `markdown` or `asciidoc`.
    format: String,
    /// The committed text; the created text when absent.
    source: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameExpectation {
    notes: Vec<Note>,
    renamed: String,
    title: String,
    path: String,
    relinked: usize,
    /// Each note's committed text after the rename, by its title then.
    sources: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteExpectation {
    notes: Vec<Note>,
    deleted: String,
    remaining: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SwitcherExpectation {
    notes: Vec<Note>,
    archived: Vec<String>,
    query: String,
    ranked: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryExpectation {
    /// `visit:N`, `back`, `forward` or `close:N`, as the shell applies them.
    steps: Vec<String>,
    current: Option<u8>,
    tabs: Vec<u8>,
    can_go_back: bool,
    can_go_forward: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TreeExpectation {
    /// Title and path of each note.
    notes: Vec<(String, String)>,
    collapsed: Vec<String>,
    rows: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TagExpectation {
    notes: Vec<Note>,
    tags: Vec<(String, u32)>,
    tag: String,
    tagged: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OutlineExpectation {
    source: String,
    format: String,
    headings: Vec<(u8, String, usize)>,
    /// A heading a link names and the line it moves to.
    link: (String, Option<usize>),
    /// The Markdown preview of `preview`: its blocks' kinds and its links.
    preview: String,
    blocks: Vec<String>,
    links: Vec<(String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EmbedExpectation {
    notes: Vec<Note>,
    /// Each embed target and what it shows: a title and block kinds, or the
    /// reason it shows only a link.
    embeds: Vec<(String, String, Vec<String>)>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "a-rename-points-every-link-at-the-new-title" => rename_case(case),
        "deleting-a-note-forgets-it-and-its-file" => delete_case(case),
        "the-switcher-ranks-titles-then-paths" => switcher_case(case),
        "back-forward-and-tabs-follow-visits" => history_case(case),
        "folders-come-before-notes-and-collapse" => tree_case(case),
        "tags-are-counted-and-select-notes" => tag_case(case),
        "headings-outline-a-note-and-links-name-them" => outline_case(case),
        "embeds-show-a-note-or-one-section" => embed_case(case),
        other => Err(format!("unknown note navigation acceptance case {other}")),
    }
}

/// Note navigation over the production vault, cores and preview.
pub fn wayfinding(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/navigation", "note-navigation", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

/// A fresh vault holding `notes`, and each note's identity by title.
fn vault_with(
    notes: &[Note],
) -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
        std::collections::BTreeMap<String, mneme_core::RecordId>,
    ),
    String,
> {
    let (temp, root, vault) = super::ui::fresh_vault()?;
    let documents = notes
        .iter()
        .map(|note| {
            let document = vault
                .create_note(&note.title, format_named(&note.format)?)
                .map_err(|error| error.to_string())?;
            if let Some(source) = note.source.as_deref() {
                super::ui::save_note(&vault, document, source)?;
            }
            Ok((note.title.clone(), document))
        })
        .collect::<Result<std::collections::BTreeMap<String, mneme_core::RecordId>, String>>()?;
    Ok((temp, root, vault, documents))
}

fn document_of(
    documents: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    title: &str,
) -> Result<mneme_core::RecordId, String> {
    documents
        .get(title)
        .copied()
        .ok_or_else(|| format!("no note titled {title}"))
}

fn committed(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<String, String> {
    Ok(vault
        .open_note(document)
        .map_err(|error| error.to_string())?
        .draft_source()
        .to_owned())
}

fn rename_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameExpectation = super::ui::decode(case)?;
    let (_temp, root, vault, documents) = vault_with(&expectation.notes)?;
    let renamed = document_of(&documents, &expectation.renamed)?;
    let change = vault
        .rename_note(
            renamed,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.title,
                path: &expectation.path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_move_revision(&root, &change, expectation.relinked)?;
    verify_relinked_notes(&vault, &documents, renamed, &expectation)
}

fn verify_move_revision(
    root: &std::path::Path,
    change: &mneme_desktop::notes::creation::NoteChange,
    relinked: usize,
) -> Result<(), String> {
    if change.relinked != relinked {
        return Err(format!("the rename relinked {} notes", change.relinked));
    }
    let current = super::ui::open_workspace(root)?
        .current_revision()
        .map_err(|error| error.to_string())?;
    if current != change.revision {
        return Err("the link updates were not committed with the move".to_owned());
    }
    Ok(())
}

fn verify_relinked_notes(
    vault: &mneme_desktop::notes::Vault,
    documents: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    renamed: mneme_core::RecordId,
    expectation: &RenameExpectation,
) -> Result<(), String> {
    for (title, expected) in &expectation.sources {
        let document = if *title == expectation.title {
            renamed
        } else {
            document_of(documents, title)?
        };
        let source = committed(vault, document)?;
        if source != *expected {
            return Err(format!("{title} committed {source:?}"));
        }
    }
    Ok(())
}

fn delete_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: DeleteExpectation = super::ui::decode(case)?;
    let (_temp, root, vault, documents) = vault_with(&expectation.notes)?;
    let deleted = document_of(&documents, &expectation.deleted)?;
    let path = vault
        .open_note(deleted)
        .map_err(|error| error.to_string())?
        .state()
        .path
        .clone();
    let working = mneme_store::payload::working_directory(&root)
        .map_err(|error| error.to_string())?
        .join(&path);
    if !working.exists() {
        return Err(format!("{path} has no working file before deletion"));
    }
    vault
        .delete_note(deleted)
        .map_err(|error| error.to_string())?;
    let remaining: Vec<String> = vault
        .notes()
        .map_err(|error| error.to_string())?
        .notes
        .into_iter()
        .map(|note| note.title)
        .collect();
    if remaining != expectation.remaining {
        return Err(format!("the vault still lists {remaining:?}"));
    }
    if working.exists() {
        return Err(format!("{path} was not purged"));
    }
    if vault.open_note(deleted).is_ok() || vault.delete_note(deleted).is_ok() {
        return Err("a deleted note can still be opened or deleted".to_owned());
    }
    Ok(())
}

fn switcher_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: SwitcherExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    for title in &expectation.archived {
        vault
            .archive_note(document_of(&documents, title)?)
            .map_err(|error| error.to_string())?;
    }
    let index = vault.index().map_err(|error| error.to_string())?;
    let ranked: Vec<&str> = mneme_notes::listing::ranking::summaries(&index, &expectation.query)
        .into_iter()
        .map(|note| note.title.as_str())
        .collect();
    if ranked != expectation.ranked {
        return Err(format!("the switcher ranked {ranked:?}"));
    }
    Ok(())
}

fn record(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

/// Apply one shell navigation step to the trail and the tabs.
fn apply_step(
    (trail, tabs): (
        mneme_notes::listing::history::Trail,
        mneme_notes::listing::history::Tabs,
    ),
    step: &str,
) -> Result<
    (
        mneme_notes::listing::history::Trail,
        mneme_notes::listing::history::Tabs,
    ),
    String,
> {
    let number = |text: &str| text.parse::<u8>().map_err(|error| error.to_string());
    if let Some(visited) = step.strip_prefix("visit:") {
        let document = record(number(visited)?);
        return Ok((trail.visit(document), tabs.show(document)));
    }
    if let Some(closed) = step.strip_prefix("close:") {
        let (tabs, next) = tabs.close(record(number(closed)?));
        // The shell opens the tab that took the closed one's place.
        return Ok(match next {
            Some(next) => (trail.visit(next), tabs.show(next)),
            None => (trail, tabs),
        });
    }
    let stepped = match step {
        "back" => trail.back(),
        "forward" => trail.forward(),
        other => return Err(format!("unknown navigation step {other}")),
    };
    Ok(match stepped {
        Ok((trail, document)) => (trail, tabs.show(document)),
        Err(trail) => (trail, tabs),
    })
}

fn history_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: HistoryExpectation = super::ui::decode(case)?;
    let mut places = (
        mneme_notes::listing::history::Trail::empty(),
        mneme_notes::listing::history::Tabs::empty(),
    );
    for step in &expectation.steps {
        places = apply_step(places, step)?;
    }
    let (trail, tabs) = places;
    let tabs_expected: Vec<mneme_core::RecordId> =
        expectation.tabs.iter().copied().map(record).collect();
    if trail.current() != expectation.current.map(record)
        || tabs.open() != tabs_expected.as_slice()
        || tabs.active() != trail.current()
        || trail.can_go_back() != expectation.can_go_back
        || trail.can_go_forward() != expectation.can_go_forward
    {
        return Err(format!("the steps left {trail:?} and {tabs:?}"));
    }
    Ok(())
}

fn tree_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TreeExpectation = super::ui::decode(case)?;
    let summaries: Vec<mneme_notes::vault::NoteSummary> = expectation
        .notes
        .iter()
        .zip(1_u8..)
        .map(|((title, path), byte)| mneme_notes::vault::NoteSummary {
            document: record(byte),
            title: title.clone(),
            path: path.clone(),
            pending_draft: false,
        })
        .collect();
    let collapsed: std::collections::BTreeSet<String> =
        expectation.collapsed.iter().cloned().collect();
    let rows: Vec<String> = mneme_notes::listing::tree::rows(summaries.iter(), &collapsed)
        .into_iter()
        .map(|row| match row {
            mneme_notes::listing::tree::Row::Folder {
                name,
                depth,
                is_collapsed,
                notes,
                ..
            } => format!(
                "{depth}:{name}/{}{notes}",
                if is_collapsed { "+" } else { "" }
            ),
            mneme_notes::listing::tree::Row::Note { summary, depth } => {
                format!("{depth}:{}", summary.title)
            }
        })
        .collect();
    if rows != expectation.rows {
        return Err(format!("the folder view is {rows:?}"));
    }
    Ok(())
}

fn tag_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: TagExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    let tags = index.tags();
    if tags != expectation.tags {
        return Err(format!("the vault's tags are {tags:?}"));
    }
    let tagged: Vec<&str> = index
        .tagged(&expectation.tag)
        .into_iter()
        .map(|note| note.title.as_str())
        .collect();
    if tagged != expectation.tagged {
        return Err(format!("{} selects {tagged:?}", expectation.tag));
    }
    Ok(())
}

/// The kind of one preview block, as fixtures name it.
fn kind(block: &mneme_desktop::preview::Block) -> String {
    match block {
        mneme_desktop::preview::Block::Heading { level, .. } => format!("heading:{level}"),
        mneme_desktop::preview::Block::Paragraph(_) => "paragraph".to_owned(),
        mneme_desktop::preview::Block::List { .. } => "list".to_owned(),
        mneme_desktop::preview::Block::Code { .. } => "code".to_owned(),
        mneme_desktop::preview::Block::Math { .. } => "math".to_owned(),
        mneme_desktop::preview::Block::Diagram { .. } => "diagram".to_owned(),
        mneme_desktop::preview::Block::Footnotes { .. } => "footnotes".to_owned(),
        mneme_desktop::preview::Block::Fallback { .. } => "fallback".to_owned(),
        mneme_desktop::preview::Block::Quote(_) => "quote".to_owned(),
        mneme_desktop::preview::Block::Admonition { .. } => "admonition".to_owned(),
        mneme_desktop::preview::Block::Image { .. } => "image".to_owned(),
        mneme_desktop::preview::Block::Rule => "rule".to_owned(),
        mneme_desktop::preview::Block::Embed { target } => format!("embed:{target}"),
        mneme_desktop::preview::Block::View { .. } => "view".to_owned(),
        mneme_desktop::preview::Block::Query { .. } => "query".to_owned(),
        mneme_desktop::preview::Block::Table { .. } => "table".to_owned(),
    }
}

/// The target and label of every link in the paragraphs of `blocks`.
fn links_of(blocks: &[mneme_desktop::preview::Block]) -> Vec<(String, String)> {
    blocks
        .iter()
        .filter_map(|block| {
            if let mneme_desktop::preview::Block::Paragraph(spans) = block {
                Some(spans)
            } else {
                None
            }
        })
        .flatten()
        .filter_map(|span| {
            if let mneme_desktop::preview::Span::Link { label, target, .. } = span {
                Some((target.clone(), label.clone()))
            } else {
                None
            }
        })
        .collect()
}

fn outline_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: OutlineExpectation = super::ui::decode(case)?;
    let format = format_named(&expectation.format)?;
    let headings: Vec<(u8, String, usize)> =
        mneme_notes::editing::outline::headings(&expectation.source, format)
            .into_iter()
            .map(|heading| (heading.level, heading.text, heading.line))
            .collect();
    if headings != expectation.headings {
        return Err(format!("the outline is {headings:?}"));
    }
    let (named, line) = &expectation.link;
    let found = mneme_notes::editing::outline::find(&expectation.source, format, named)
        .map(|heading| heading.line);
    if found != *line {
        return Err(format!("a link to {named:?} moves to line {found:?}"));
    }
    let blocks =
        mneme_desktop::preview::parse_in(mneme_notes::Format::Markdown, &expectation.preview);
    let kinds: Vec<String> = blocks.iter().map(kind).collect();
    if kinds != expectation.blocks {
        return Err(format!("the preview blocks are {kinds:?}"));
    }
    let links = links_of(&blocks);
    if links != expectation.links {
        return Err(format!("the preview links are {links:?}"));
    }
    Ok(())
}

fn embed_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: EmbedExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, _) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    for (target, shown, kinds) in &expectation.embeds {
        let (label, found) = match mneme_desktop::preview::transclusion::resolve(&index, target) {
            mneme_desktop::preview::transclusion::Embedded::Note { title, blocks } => {
                (title, blocks.iter().map(kind).collect())
            }
            mneme_desktop::preview::transclusion::Embedded::Missing(reason) => (reason, Vec::new()),
        };
        if label != *shown || found != *kinds {
            return Err(format!("{target} shows {label:?} with {found:?}"));
        }
    }
    Ok(())
}
