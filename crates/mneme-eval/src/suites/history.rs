//! Acceptance cases for bounded committed note history, comparison, restore and erasure.
//!
//! Each case uses the desktop vault and a real workspace with engine-backed revision commits.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MetadataExpectation {
    title: String,
    actor: String,
    sources: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ComparisonExpectation {
    title: String,
    older: String,
    current: String,
    removed: Vec<String>,
    added: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestoreExpectation {
    title: String,
    older: String,
    later: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PagingExpectation {
    title: String,
    versions: usize,
    max_page: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ForgottenExpectation {
    title: String,
    forgotten: String,
    current: String,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "versions-list-newest-first-with-engine-metadata-and-size" => metadata_case(case),
        "comparison-shows-removed-and-added-lines" => comparison_case(case),
        "restoration-creates-a-new-revision-and-keeps-later-versions" => restore_case(case),
        "history-pages-stay-within-the-engine-bound" => paging_case(case),
        "forgotten-source-is-absent-from-history-and-comparison" => forgotten_case(case),
        other => Err(format!("unknown version history acceptance case {other}")),
    }
}

/// Run version history cases over the desktop adapter and a real workspace.
pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/history", "version-history", run_case)
}

fn seed(
    vault: &mneme_desktop::notes::Vault,
    title: &str,
    sources: &[String],
) -> Result<mneme_core::RecordId, String> {
    let document = vault
        .create_note(title, mneme_notes::Format::Markdown)
        .map_err(|error| error.to_string())?;
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    for source in sources {
        controller
            .set_draft(source)
            .map_err(|error| error.to_string())?;
        controller.save_draft().map_err(|error| error.to_string())?;
    }
    Ok(document)
}

fn metadata_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MetadataExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let document = seed(&vault, &expectation.title, &expectation.sources)?;
    let page = vault
        .history_page(document, None)
        .map_err(|error| error.to_string())?;
    if page.entries.len() < expectation.sources.len() {
        return Err(format!(
            "history listed only {} retained versions",
            page.entries.len()
        ));
    }
    if page
        .entries
        .windows(2)
        .any(|pair| pair[0].sequence <= pair[1].sequence)
    {
        return Err("history is not ordered newest first".to_owned());
    }
    verify_engine_metadata(&vault, document, &page.entries, &expectation.actor)?;
    verify_size_changes(&vault, document, &page.entries, expectation.sources.last())
}

fn verify_engine_metadata(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    entries: &[mneme_desktop::notes::revisions::NoteHistoryEntry],
    expected_actor: &str,
) -> Result<(), String> {
    let workspace = vault
        .open_workspace_handle()
        .map_err(|error| error.to_string())?;
    let engine_page = workspace
        .record_revision_commits(document, None)
        .map_err(|error| error.to_string())?;
    for entry in entries {
        let commit = engine_page
            .entries
            .iter()
            .find(|item| item.commit.sequence == entry.sequence)
            .ok_or_else(|| format!("engine has no commit at sequence {}", entry.sequence))?;
        if entry.actor != expected_actor
            || entry.actor != commit.commit.actor
            || entry.committed_at_ns != commit.commit.committed_at_ns
        {
            return Err(format!(
                "revision {} metadata differs from its engine commit",
                entry.sequence
            ));
        }
    }
    Ok(())
}

fn verify_size_changes(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    entries: &[mneme_desktop::notes::revisions::NoteHistoryEntry],
    current: Option<&String>,
) -> Result<(), String> {
    let current = current.ok_or_else(|| "fixture has no current source".to_owned())?;
    let current_size = i64::try_from(current.len()).map_err(|error| error.to_string())?;
    for entry in entries {
        let source = vault
            .read_history_revision(document, entry.sequence)
            .map_err(|error| error.to_string())?;
        let version_size = i64::try_from(source.source.len()).map_err(|error| error.to_string())?;
        if entry.current_minus_revision_bytes != current_size - version_size {
            return Err(format!(
                "revision {} has an incorrect source-size change",
                entry.sequence
            ));
        }
    }
    Ok(())
}

fn comparison_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ComparisonExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let sources = vec![expectation.older.clone(), expectation.current.clone()];
    let document = seed(&vault, &expectation.title, &sources)?;
    let page = vault
        .history_page(document, None)
        .map_err(|error| error.to_string())?;
    let sequence = sequence_for_source(&vault, document, &page.entries, &expectation.older)?;
    let comparison = vault
        .compare_history(document, sequence, &expectation.current)
        .map_err(|error| error.to_string())?;
    if comparison.source != expectation.older {
        return Err("comparison did not use the selected retained source".to_owned());
    }
    verify_diff_lines(&comparison.lines, &expectation.removed, &expectation.added)
}

fn verify_diff_lines(
    lines: &[mneme_notes::listing::revisions::LineChange],
    removed: &[String],
    added: &[String],
) -> Result<(), String> {
    for expected in removed {
        if !lines.iter().any(|line| {
            line.kind == mneme_notes::listing::revisions::Kind::Removed && line.text == *expected
        }) {
            return Err(format!("comparison omitted removed line {expected:?}"));
        }
    }
    for expected in added {
        if !lines.iter().any(|line| {
            line.kind == mneme_notes::listing::revisions::Kind::Added && line.text == *expected
        }) {
            return Err(format!("comparison omitted added line {expected:?}"));
        }
    }
    Ok(())
}

fn restore_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RestoreExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let document = seed(
        &vault,
        &expectation.title,
        &[expectation.older.clone(), expectation.later.clone()],
    )?;
    let before = vault
        .history_page(document, None)
        .map_err(|error| error.to_string())?;
    let later_sequence =
        sequence_for_source(&vault, document, &before.entries, &expectation.later)?;
    let mut controller = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    controller
        .set_draft(&expectation.older)
        .map_err(|error| error.to_string())?;
    controller.save_draft().map_err(|error| error.to_string())?;
    if controller.state().source != expectation.older {
        return Err("restored source did not become current".to_owned());
    }
    verify_restored_versions(&vault, document, &expectation, later_sequence)
}

fn verify_restored_versions(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    expectation: &RestoreExpectation,
    later_sequence: u64,
) -> Result<(), String> {
    let page = vault
        .history_page(document, None)
        .map_err(|error| error.to_string())?;
    let latest = page
        .entries
        .first()
        .ok_or_else(|| "restored note has no history".to_owned())?;
    if latest.sequence <= later_sequence
        || vault
            .read_history_revision(document, latest.sequence)
            .map_err(|error| error.to_string())?
            .source
            != expectation.older
    {
        return Err("restore did not commit the older text as a new latest version".to_owned());
    }
    let later = vault
        .read_history_revision(document, later_sequence)
        .map_err(|error| error.to_string())?;
    if later.source != expectation.later {
        return Err("restore rewrote or removed the later revision".to_owned());
    }
    Ok(())
}

fn paging_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: PagingExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let sources = (0..expectation.versions)
        .map(|number| format!("# {}\n\nVersion {number}.\n", expectation.title))
        .collect::<Vec<_>>();
    let document = seed(&vault, &expectation.title, &sources)?;
    verify_pages(&vault, document, &expectation)
}

fn verify_pages(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    expectation: &PagingExpectation,
) -> Result<(), String> {
    let expected_count = expectation
        .versions
        .checked_add(1)
        .ok_or_else(|| "fixture version count overflows".to_owned())?;
    let mut cursor = None;
    let mut sequences = Vec::with_capacity(expected_count);
    let mut is_first = true;
    loop {
        let page = vault
            .history_page(document, cursor)
            .map_err(|error| error.to_string())?;
        if page.entries.len() > expectation.max_page {
            return Err("a history page exceeded its declared bound".to_owned());
        }
        if is_first && (!page.has_more || page.entries.len() != expectation.max_page) {
            return Err("the fixture did not exercise the bounded older-page cursor".to_owned());
        }
        is_first = false;
        sequences.extend(page.entries.iter().map(|entry| entry.sequence));
        if !page.has_more {
            break;
        }
        let next = page
            .next_before_sequence
            .ok_or_else(|| "a history page omitted its next cursor".to_owned())?;
        if cursor == Some(next) {
            return Err("history paging repeated its cursor".to_owned());
        }
        cursor = Some(next);
    }
    if sequences.windows(2).any(|pair| pair[0] <= pair[1]) {
        return Err("history pages are not globally newest first".to_owned());
    }
    if sequences.len() != expected_count {
        return Err(format!(
            "history returned {} versions instead of {expected_count}",
            sequences.len()
        ));
    }
    Ok(())
}

fn forgotten_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: ForgottenExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = super::ui::fresh_vault()?;
    let document = seed(
        &vault,
        &expectation.title,
        &[expectation.forgotten.clone(), expectation.current.clone()],
    )?;
    let before = vault
        .history_page(document, None)
        .map_err(|error| error.to_string())?;
    let sequence = sequence_for_source(&vault, document, &before.entries, &expectation.forgotten)?;
    vault
        .delete_note(document)
        .map_err(|error| error.to_string())?;
    let page = vault
        .history_page(document, None)
        .map_err(|error| error.to_string())?;
    if page.entries.iter().any(|entry| entry.sequence == sequence) {
        return Err("history listed a version after its source was forgotten".to_owned());
    }
    match vault.compare_history(document, sequence, &expectation.current) {
        Ok(comparison) if comparison.source.contains(&expectation.forgotten) => {
            Err("a forgotten source remained readable through comparison".to_owned())
        }
        Ok(_) => Err("comparison returned a forgotten version".to_owned()),
        Err(error) if error.to_string().contains(&expectation.forgotten) => {
            Err("the forgotten text appeared in a comparison error".to_owned())
        }
        Err(_) => Ok(()),
    }
}

fn sequence_for_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    entries: &[mneme_desktop::notes::revisions::NoteHistoryEntry],
    expected_source: &str,
) -> Result<u64, String> {
    for entry in entries {
        if vault
            .read_history_revision(document, entry.sequence)
            .map_err(|error| error.to_string())?
            .source
            == expected_source
        {
            return Ok(entry.sequence);
        }
    }
    Err("history did not include the expected source".to_owned())
}
