//! Acceptance cases for the desktop's saved note, heading, and search targets.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoreExpectation {
    expected_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RenameExpectation {
    renamed_title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MissingExpectation {
    label_prefix: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OrderExpectation {
    after_move: Vec<String>,
    after_remove: Vec<String>,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "store-round-trip-uses-config-directory" => store_round_trip(case),
        "renamed-note-keeps-bookmark-identity" => rename_following(case),
        "forgotten-and-archived-notes-show-as-missing" => missing_targets(case),
        "bookmark-order-and-removal-are-stable" => ordering(case),
        other => Err(format!("unknown bookmark acceptance case {other}")),
    }
}

/// Bookmarks over the real per-vault prefs store and production vault index.
pub fn run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/bookmarks", "bookmarks", run_case)
}

fn fresh_vault() -> Result<
    (
        tempfile::TempDir,
        std::path::PathBuf,
        mneme_desktop::notes::Vault,
    ),
    String,
> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().to_path_buf();
    mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let vault = mneme_desktop::notes::Vault::open(&root, "bookmarks-eval", super::ui::scope()?);
    Ok((temp, root, vault))
}

fn workspace_entries(root: &std::path::Path) -> Result<Vec<std::ffi::OsString>, String> {
    let mut names = std::fs::read_dir(root)
        .map_err(|error| error.to_string())?
        .map(|entry| {
            entry
                .map(|entry| entry.file_name())
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, String>>()?;
    names.sort();
    Ok(names)
}

fn store_round_trip(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: StoreExpectation = super::ui::decode(case)?;
    let (_temp, root, vault) = fresh_vault()?;
    let document = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let settings = tempfile::tempdir().map_err(|error| error.to_string())?;
    let before = workspace_entries(&root)?;
    let mut store = mneme_desktop::notes::prefs::Store::open(settings.path(), &root)?;
    let expected = vec![
        mneme_desktop::notes::pins::Target::document(document),
        mneme_desktop::notes::pins::Target::Search {
            query: "garden phrase".to_owned(),
            mode: mneme_desktop::notes::pins::SearchMode::Content,
        },
    ];
    store.put("bookmarks", &expected)?;
    if workspace_entries(&root)? != before
        || store.file().starts_with(&root)
        || !store.file().starts_with(settings.path())
    {
        return Err(
            "bookmark settings changed the workspace instead of the config directory".to_owned(),
        );
    }
    drop(store);
    let reopened = mneme_desktop::notes::prefs::Store::open(settings.path(), &root)?;
    let actual = reopened.section::<Vec<mneme_desktop::notes::pins::Target>>("bookmarks");
    if actual != Some(expected.clone()) || expected.len() != expectation.expected_count {
        return Err(format!("bookmark store round trip returned {actual:?}"));
    }
    Ok(())
}

fn rename_following(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: RenameExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let document = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    vault
        .rename_note(
            document,
            mneme_desktop::notes::creation::RenameRequest {
                title: &expectation.renamed_title,
                path: "renamed-alpha.adoc",
            },
        )
        .map_err(|error| error.to_string())?;
    verify_bookmark_target(&vault, document, &expectation.renamed_title)
}

fn verify_bookmark_target(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    expected_title: &str,
) -> Result<(), String> {
    let index = vault.index().map_err(|error| error.to_string())?;
    let target = mneme_desktop::notes::pins::Target::document(document);
    let label = mneme_desktop::notes::pins::label(&target, Some(&index));
    let opened = vault
        .open_note(document)
        .map_err(|error| error.to_string())?;
    let is_current = label == expected_title
        && mneme_desktop::notes::pins::resolve_document(&target, Some(&index)) == Some(document)
        && opened.state().document == document
        && opened.state().title == expected_title;
    if !is_current {
        return Err(format!(
            "renamed bookmark resolved to {label:?}, not the current note"
        ));
    }
    Ok(())
}

fn missing_targets(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: MissingExpectation = super::ui::decode(case)?;
    let (_temp, _root, vault) = fresh_vault()?;
    let archived = vault
        .create_note("Archived", mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    let forgotten = vault
        .create_note("Forgotten", mneme_notes::Format::AsciiDoc)
        .map_err(|error| error.to_string())?;
    vault
        .archive_note(archived)
        .map_err(|error| error.to_string())?;
    forget_source(&vault, forgotten)?;
    let index = vault.index().map_err(|error| error.to_string())?;
    for document in [archived, forgotten] {
        let target = mneme_desktop::notes::pins::Target::document(document);
        let label = mneme_desktop::notes::pins::label(&target, Some(&index));
        if !label.starts_with(&expectation.label_prefix)
            || mneme_desktop::notes::pins::resolve_document(&target, Some(&index)).is_some()
        {
            return Err(format!(
                "unavailable bookmark was not shown as missing: {label:?}"
            ));
        }
    }
    Ok(())
}

fn forget_source(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<(), String> {
    let mut workspace = mneme_store::Workspace::open(
        vault.root(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let source = mneme_doc::Documents::new(&mut workspace)
        .document(document)
        .map_err(|error| error.to_string())?
        .source
        .source;
    let base_revision = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "bookmarks-eval".to_owned(),
            scope: super::ui::scope()?,
            base_revision,
            idempotency_key: "forget-bookmarked-source".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn query_order(targets: &[mneme_desktop::notes::pins::Target]) -> Vec<String> {
    targets
        .iter()
        .filter_map(|target| match target {
            mneme_desktop::notes::pins::Target::Search { query, mode: _ } => Some(query.clone()),
            mneme_desktop::notes::pins::Target::Document { .. } => None,
            mneme_desktop::notes::pins::Target::Heading { .. } => None,
        })
        .collect()
}

fn ordering(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: OrderExpectation = super::ui::decode(case)?;
    let targets: Vec<_> = ["alpha", "beta", "gamma"]
        .into_iter()
        .map(|query| mneme_desktop::notes::pins::Target::Search {
            query: query.to_owned(),
            mode: mneme_desktop::notes::pins::SearchMode::Filter,
        })
        .collect();
    let moved = mneme_desktop::notes::pins::moved(
        &targets,
        1,
        mneme_desktop::notes::pins::MoveDirection::Up,
    )
    .ok_or_else(|| "bookmark could not move up".to_owned())?;
    let removed = mneme_desktop::notes::pins::removed(&moved, 1)
        .ok_or_else(|| "bookmark could not be removed".to_owned())?;
    if query_order(&moved) != expectation.after_move
        || query_order(&removed) != expectation.after_remove
        || mneme_desktop::notes::pins::moved(
            &targets,
            0,
            mneme_desktop::notes::pins::MoveDirection::Up,
        )
        .is_some()
        || mneme_desktop::notes::pins::moved(
            &targets,
            targets.len(),
            mneme_desktop::notes::pins::MoveDirection::Up,
        )
        .is_some()
        || mneme_desktop::notes::pins::removed(&targets, targets.len()).is_some()
        || mneme_desktop::notes::pins::inserted(&targets, targets[0].clone()) != targets
    {
        return Err("bookmark reordering or removal changed an unrelated target".to_owned());
    }
    Ok(())
}
