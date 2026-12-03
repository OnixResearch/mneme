//! Acceptance suite for aliases and unlinked mentions in committed notes.
//!
//! Cases exercise the production note index, link resolver and desktop vault
//! against isolated real workspaces.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Note {
    title: String,
    format: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AliasExpectation {
    notes: Vec<Note>,
    resolutions: Vec<(String, String)>,
    backlink_target: String,
    backlinks: Vec<String>,
    switcher_query: String,
    completion_prefix: String,
    completion_alias: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameExpectation {
    notes: Vec<Note>,
    target: String,
    source_note: String,
    alias: String,
    new_title: String,
    new_path: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScanExpectation {
    notes: Vec<Note>,
    target: String,
    matches: Vec<(String, String, usize)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RewriteExpectation {
    notes: Vec<Note>,
    target: String,
    source_note: String,
    first_text: String,
    second_text: String,
    expected_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StaleExpectation {
    notes: Vec<Note>,
    target: String,
    source_note: String,
    listed_text: String,
    changed_source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DraftExpectation {
    notes: Vec<Note>,
    target: String,
    source_note: String,
    listed_text: String,
    draft: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "aliases-resolve-and-collisions-are-ambiguous" => aliases_case(case),
        "renaming-keeps-alias-links-untouched" => rename_case(case),
        "mentions-skip-code-links-and-longer-words" => scan_case(case),
        "linking-one-mention-commits-only-that-occurrence" => rewrite_case(case),
        "changed-mentions-are-refused" => stale_case(case),
        "linking-a-mention-refuses-a-note-with-a-draft" => draft_case(case),
        other => Err(format!(
            "unknown aliases and mentions acceptance case {other}"
        )),
    }
}

fn rename_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    let target = document_of(&documents, &expectation.target)?;
    let source = document_of(&documents, &expectation.source_note)?;
    let change = vault
        .rename_note(
            target,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.new_title,
                path: &expectation.new_path,
            },
        )
        .map_err(|error| error.to_string())?;
    verify_relinked_source(&vault, source, &change, &expectation)?;
    verify_alias_backlink(&vault, target, source, &expectation.alias)
}

fn verify_relinked_source(
    vault: &mneme_desktop::notes::Vault,
    source: mneme_core::RecordId,
    change: &mneme_desktop::notes::creation::NoteChange,
    expectation: &RenameExpectation,
) -> Result<(), String> {
    if change.relinked != 1 {
        return Err(format!(
            "the rename rewrote {} source notes",
            change.relinked
        ));
    }
    let actual = committed_source(vault, source)?;
    if actual != expectation.expected_source {
        return Err(format!("the renamed source became {actual:?}"));
    }
    Ok(())
}

fn verify_alias_backlink(
    vault: &mneme_desktop::notes::Vault,
    target: mneme_core::RecordId,
    source: mneme_core::RecordId,
    alias: &str,
) -> Result<(), String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    if index.resolve(alias) != mneme_notes::linking::Resolution::Resolved(target) {
        return Err("the retained alias did not resolve after the rename".to_owned());
    }
    let backlinks = index
        .links(target)
        .ok_or_else(|| "the renamed note has no link report".to_owned())?
        .backlinks;
    if backlinks.iter().all(|note| note.document != source) {
        return Err("the unchanged alias link stopped being a backlink".to_owned());
    }
    Ok(())
}

/// Alias resolution, bounded scanning and one-occurrence edits over a real vault.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/mentions", "aliases-and-mentions", run_case)
}

fn format_named(name: &str) -> Result<mneme_notes::Format, String> {
    match name {
        "markdown" => Ok(mneme_notes::Format::Markdown),
        "asciidoc" => Ok(mneme_notes::Format::AsciiDoc),
        other => Err(format!("unknown note format {other}")),
    }
}

fn vault_with(
    notes: &[Note],
) -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
        std::collections::HashMap<String, mneme_core::RecordId>,
    ),
    String,
> {
    let (temp, root, vault) = super::ui::fresh_vault()?;
    let mut documents = std::collections::HashMap::with_capacity(notes.len());
    for note in notes {
        let document = vault
            .create_note(&note.title, format_named(&note.format)?)
            .map_err(|error| error.to_string())?;
        super::ui::save_note(&vault, document, &note.source)?;
        documents.insert(note.title.clone(), document);
    }
    Ok((temp, root, vault, documents))
}

fn document_of(
    documents: &std::collections::HashMap<String, mneme_core::RecordId>,
    title: &str,
) -> Result<mneme_core::RecordId, String> {
    documents
        .get(title)
        .copied()
        .ok_or_else(|| format!("no note titled {title}"))
}

fn aliases_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: AliasExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    for (target, expected) in &expectation.resolutions {
        let resolution = index.resolve(target);
        let is_match = if expected == "ambiguous" {
            matches!(resolution, mneme_notes::linking::Resolution::Ambiguous)
        } else {
            match resolution {
                mneme_notes::linking::Resolution::Resolved(document) => index
                    .note(document)
                    .is_some_and(|note| note.title == *expected),
                mneme_notes::linking::Resolution::Unresolved
                | mneme_notes::linking::Resolution::Ambiguous => false,
            }
        };
        if !is_match {
            return Err(format!("{target:?} did not resolve as {expected:?}"));
        }
    }
    verify_alias_backlinks(&index, &documents, &expectation)?;
    verify_alias_candidates(&index, &expectation)
}

fn verify_alias_backlinks(
    index: &mneme_notes::vault::NoteIndex,
    documents: &std::collections::HashMap<String, mneme_core::RecordId>,
    expectation: &AliasExpectation,
) -> Result<(), String> {
    let target = document_of(documents, &expectation.backlink_target)?;
    let links = index
        .links(target)
        .ok_or_else(|| "the aliased note has no link report".to_owned())?;
    let backlinks: Vec<String> = links
        .backlinks
        .iter()
        .map(|note| note.title.clone())
        .collect();
    if backlinks != expectation.backlinks {
        return Err(format!("the alias backlinks were {backlinks:?}"));
    }
    Ok(())
}

fn verify_alias_candidates(
    index: &mneme_notes::vault::NoteIndex,
    expectation: &AliasExpectation,
) -> Result<(), String> {
    let switcher = mneme_notes::listing::ranking::summaries(index, &expectation.switcher_query);
    if switcher
        .first()
        .is_none_or(|note| note.title != expectation.backlink_target)
    {
        return Err("the switcher did not return the note that owns the alias".to_owned());
    }
    let candidates =
        mneme_notes::editing::completion::candidates(index, &expectation.completion_prefix);
    if candidates.first().is_none_or(|candidate| {
        candidate.title != expectation.backlink_target
            || candidate.alias.as_deref() != Some(expectation.completion_alias.as_str())
            || candidate.insertion() != format!("{}]]", expectation.completion_alias)
    }) {
        return Err("link completion did not name the owning note and alias".to_owned());
    }
    Ok(())
}

fn scan_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ScanExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    let target = document_of(&documents, &expectation.target)?;
    let report = vault
        .index()
        .map_err(|error| error.to_string())?
        .unlinked_occurrences(target)
        .ok_or_else(|| "the target note is absent from its index".to_owned())?;
    let mut found: Vec<(String, String, usize)> = report
        .occurrences
        .iter()
        .map(|occurrence| {
            (
                occurrence.note.title.clone(),
                occurrence.text.clone(),
                occurrence.line,
            )
        })
        .collect();
    found.sort();
    if found != expectation.matches {
        return Err(format!("the scanner returned {found:?}"));
    }
    if !report.exhaustive || report.truncated {
        return Err("the small mention fixture did not scan exhaustively".to_owned());
    }
    Ok(())
}

fn rewrite_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RewriteExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    let target = document_of(&documents, &expectation.target)?;
    let source = document_of(&documents, &expectation.source_note)?;
    link_matching(&vault, target, source, &expectation.first_text)?;
    link_matching(&vault, target, source, &expectation.second_text)?;
    let actual = committed_source(&vault, source)?;
    if actual != expectation.expected_source {
        return Err(format!("the committed source was {actual:?}"));
    }
    Ok(())
}

fn link_matching(
    vault: &mneme_desktop::notes::Vault,
    target: mneme_core::RecordId,
    source: mneme_core::RecordId,
    text: &str,
) -> Result<(), String> {
    let links = vault.links_for(target).map_err(|error| error.to_string())?;
    let occurrence = links
        .mentions
        .occurrences
        .iter()
        .find(|occurrence| occurrence.note.document == source && occurrence.text == text)
        .ok_or_else(|| format!("no unlinked {text:?} occurrence was listed"))?;
    let before = links.metadata.revision;
    vault
        .link_mention(target, occurrence)
        .map_err(|error| error.to_string())?;
    let after = vault
        .index()
        .map_err(|error| error.to_string())?
        .key()
        .revision;
    if after == before {
        return Err("linking the occurrence did not commit a new revision".to_owned());
    }
    Ok(())
}

fn committed_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<String, String> {
    Ok(vault
        .open_note(document)
        .map_err(|error| error.to_string())?
        .state()
        .source
        .to_owned())
}

fn listed_occurrence(
    vault: &mneme_desktop::notes::Vault,
    target: mneme_core::RecordId,
    source: mneme_core::RecordId,
    text: &str,
) -> Result<mneme_notes::linking::mentions::Occurrence, String> {
    vault
        .links_for(target)
        .map_err(|error| error.to_string())?
        .mentions
        .occurrences
        .into_iter()
        .find(|occurrence| occurrence.note.document == source && occurrence.text == text)
        .ok_or_else(|| format!("no unlinked {text:?} occurrence was listed"))
}

fn stale_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: StaleExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    let target = document_of(&documents, &expectation.target)?;
    let source = document_of(&documents, &expectation.source_note)?;
    let occurrence = listed_occurrence(&vault, target, source, &expectation.listed_text)?;
    super::ui::save_note(&vault, source, &expectation.changed_source)?;
    let refusal = vault.link_mention(target, &occurrence);
    if refusal.is_ok()
        || !refusal
            .err()
            .is_some_and(|error| error.to_string().contains("changed since"))
    {
        return Err("a mention from an older revision was not refused".to_owned());
    }
    let actual = committed_source(&vault, source)?;
    if actual != expectation.changed_source {
        return Err("refusing the stale mention changed the newer source".to_owned());
    }
    Ok(())
}

fn draft_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: DraftExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault, documents) = vault_with(&expectation.notes)?;
    let target = document_of(&documents, &expectation.target)?;
    let source = document_of(&documents, &expectation.source_note)?;
    let occurrence = listed_occurrence(&vault, target, source, &expectation.listed_text)?;
    let mut controller = vault.open_note(source).map_err(|error| error.to_string())?;
    controller
        .set_draft(&expectation.draft)
        .map_err(|error| error.to_string())?;
    let refusal = vault.link_mention(target, &occurrence);
    if refusal.is_ok()
        || !refusal
            .err()
            .is_some_and(|error| error.to_string().contains("unsaved changes"))
    {
        return Err("linking a mention overwrote or accepted a draft".to_owned());
    }
    let inventory = controller
        .available_drafts()
        .map_err(|error| error.to_string())?;
    if controller.draft_source() != expectation.draft
        || controller.state().draft.is_none()
        || !inventory
            .candidates
            .iter()
            .any(|candidate| candidate.draft.source == expectation.draft)
    {
        return Err("the refused draft did not remain recoverable".to_owned());
    }
    if committed_source(&vault, source)?
        != expectation
            .notes
            .iter()
            .find(|note| note.title == expectation.source_note)
            .ok_or_else(|| "the source note fixture is missing".to_owned())?
            .source
    {
        return Err("refusing the mention changed the committed source".to_owned());
    }
    Ok(())
}
