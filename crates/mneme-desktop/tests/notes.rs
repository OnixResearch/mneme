//! Vault navigation, note creation, and derived link behavior over real
//! workspaces, working files, and committed sources.

#![allow(clippy::expect_used)]

use std::path::Path;

use mneme_core::{ScopeClass, ScopeId};
use mneme_desktop::model::UiError;
use mneme_desktop::notes::{LINK_SOURCE_LIMIT, Vault, normalize_link_target};
use mneme_store::{Workspace, WorkspaceConfig, blob};
use tempfile::TempDir;

fn scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "birch").expect("scope")
}

fn workspace() -> TempDir {
    let temp = tempfile::tempdir().expect("temp");
    Workspace::create(temp.path(), WorkspaceConfig::default()).expect("workspace");
    temp
}

fn vault(root: &Path) -> Vault {
    Vault::open(root, "ui-test", scope())
}

fn write_note(root: &Path, path: &str, source: &str) {
    blob::publish_working_file(root, path, source.as_bytes()).expect("working file");
}

#[test]
fn vault_lists_created_notes_deterministically_and_marks_drafts() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault.create_note("Alpha").expect("alpha");
    vault.create_note("beta").expect("beta");
    let listing = vault.notes().expect("notes");
    assert_eq!(
        listing
            .notes
            .iter()
            .map(|note| note.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha", "beta"]
    );
    assert_eq!(listing.total, 2);
    assert!(!listing.truncated);
    assert!(listing.notes.iter().all(|note| !note.pending_draft));
    assert_eq!(listing, vault.notes().expect("stable listing"));

    let mut controller = vault.open_note(alpha).expect("open alpha");
    controller
        .set_draft("= Alpha\n\nunsaved words\n")
        .expect("draft");
    let listing = vault.notes().expect("notes with draft");
    let alpha_note = listing
        .notes
        .iter()
        .find(|note| note.document == alpha)
        .expect("alpha note");
    assert!(alpha_note.pending_draft);
}

#[test]
fn vault_filters_by_scope() {
    let temp = workspace();
    vault(temp.path()).create_note("Cedar note").expect("cedar");
    Vault::open(temp.path(), "ui-test", other_scope())
        .create_note("Birch note")
        .expect("birch");
    let listing = vault(temp.path()).notes().expect("notes");
    assert_eq!(listing.notes.len(), 1);
    assert_eq!(listing.notes[0].title, "Cedar note");
}

#[test]
fn note_creation_refuses_collisions_and_invalid_titles_without_committing() {
    let temp = workspace();
    let vault = vault(temp.path());
    vault.create_note("Alpha").expect("alpha");
    let records = Workspace::open(temp.path(), WorkspaceConfig::default())
        .expect("workspace")
        .snapshot()
        .expect("snapshot")
        .records
        .len();

    assert!(matches!(
        vault.create_note("Alpha"),
        Err(UiError::Conflict(_))
    ));
    assert!(matches!(vault.create_note(""), Err(UiError::State(_))));
    assert!(matches!(
        vault.create_note("bad\u{7}title"),
        Err(UiError::State(_))
    ));
    assert!(matches!(
        vault.create_note(&"x".repeat(201)),
        Err(UiError::State(_))
    ));
    assert_eq!(
        Workspace::open(temp.path(), WorkspaceConfig::default())
            .expect("workspace")
            .snapshot()
            .expect("snapshot")
            .records
            .len(),
        records
    );

    // A slug that already has a committed document is a collision even when
    // the requested title differs in case or punctuation.
    assert!(matches!(
        vault.create_note("alpha!"),
        Err(UiError::Conflict(_))
    ));
}

#[test]
fn links_and_backlinks_come_from_committed_sources_only() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault.create_note("Alpha").expect("alpha");
    let beta = vault.create_note("Beta").expect("beta");
    let gamma = vault.create_note("Gamma").expect("gamma");
    let delta = vault.create_note("Delta").expect("delta");

    let mut beta_controller = vault.open_note(beta).expect("open beta");
    beta_controller
        .set_draft("= Beta\n\nSee [[Alpha]] and [[Missing note]].\n")
        .expect("draft");
    beta_controller.save_draft().expect("save beta");
    let mut gamma_controller = vault.open_note(gamma).expect("open gamma");
    gamma_controller
        .set_draft("= Gamma\n\nSee [[alpha|the first note]].\n")
        .expect("draft");
    gamma_controller.save_draft().expect("save gamma");
    let mut delta_controller = vault.open_note(delta).expect("open delta");
    delta_controller
        .set_draft("= Delta\n\nDraft link [[Alpha]].\n")
        .expect("draft");

    let alpha_links = vault.links_for(alpha).expect("alpha links");
    assert!(alpha_links.outgoing.is_empty());
    assert_eq!(
        alpha_links
            .backlinks
            .iter()
            .map(|note| note.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Beta", "Gamma"]
    );
    assert_eq!(alpha_links.scanned, 3);

    let beta_links = vault.links_for(beta).expect("beta links");
    let resolved = beta_links
        .outgoing
        .iter()
        .find(|link| link.target == "Alpha")
        .expect("alpha link");
    assert_eq!(resolved.resolved, Some(alpha));
    assert!(resolved.problem.is_none());
    let missing = beta_links
        .outgoing
        .iter()
        .find(|link| link.target == "Missing note")
        .expect("missing link");
    assert!(missing.resolved.is_none());
    assert!(missing.problem.is_some());

    let gamma_links = vault.links_for(gamma).expect("gamma links");
    assert_eq!(gamma_links.outgoing[0].label, "the first note");
    assert_eq!(gamma_links.outgoing[0].resolved, Some(alpha));
}

#[test]
fn ambiguous_targets_are_reported_not_guessed() {
    let temp = workspace();
    let vault = vault(temp.path());
    vault.create_note("Duplicate").expect("first");
    // A second committed document with the same title at another path.
    write_note(
        temp.path(),
        "notes/second.adoc",
        "= Duplicate\n\nsecond body\n",
    );
    let base = Workspace::open(temp.path(), WorkspaceConfig::default())
        .expect("workspace")
        .current_revision()
        .expect("base");
    let mut workspace = Workspace::open(temp.path(), WorkspaceConfig::default()).expect("reopen");
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "second".to_owned(),
            document_id: None,
            path: "notes/second.adoc".to_owned(),
            title: Some("Duplicate".to_owned()),
            policy: mneme_doc::DocumentPolicy::default(),
            render_config: mneme_doc::RenderConfig::default(),
        })
        .expect("second document");
    let linker = vault.create_note("Linker").expect("linker");
    let mut controller = vault.open_note(linker).expect("open linker");
    controller
        .set_draft("= Linker\n\nSee [[Duplicate]].\n")
        .expect("draft");
    controller.save_draft().expect("save linker");
    let links = vault.links_for(linker).expect("links");
    assert_eq!(links.outgoing.len(), 1);
    assert!(links.outgoing[0].resolved.is_none());
    assert_eq!(
        links.outgoing[0].problem,
        Some(mneme_desktop::notes::LinkProblem::Ambiguous)
    );
}

#[test]
fn oversized_sources_are_skipped_and_labeled() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault.create_note("Alpha").expect("alpha");
    let mut huge = format!("= Huge\n\n{}\n[[Alpha]]\n", "x".repeat(LINK_SOURCE_LIMIT));
    huge.truncate(LINK_SOURCE_LIMIT + 64);
    write_note(temp.path(), "huge.adoc", &huge);
    let base = Workspace::open(temp.path(), WorkspaceConfig::default())
        .expect("workspace")
        .current_revision()
        .expect("base");
    let mut workspace = Workspace::open(temp.path(), WorkspaceConfig::default()).expect("reopen");
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "huge".to_owned(),
            document_id: None,
            path: "huge.adoc".to_owned(),
            title: Some("Huge".to_owned()),
            policy: mneme_doc::DocumentPolicy::default(),
            render_config: mneme_doc::RenderConfig::default(),
        })
        .expect("huge document");
    let links = vault.links_for(alpha).expect("links");
    assert!(links.backlinks.is_empty());
    assert_eq!(links.skipped.len(), 1);
    assert!(links.skipped[0].contains("Huge"));
}

#[test]
fn out_of_scope_documents_are_denied() {
    let temp = workspace();
    let cedar = vault(temp.path());
    let alpha = cedar.create_note("Alpha").expect("alpha");
    let out = Vault::open(temp.path(), "ui-test", other_scope());
    let beta = out.create_note("Beta").expect("beta");
    assert!(matches!(cedar.links_for(beta), Err(UiError::Denied)));
    assert!(matches!(cedar.open_note(beta), Err(UiError::Denied)));
    let alpha_links = cedar.links_for(alpha).expect("alpha links");
    assert!(alpha_links.outgoing.is_empty());
    assert!(alpha_links.backlinks.is_empty());
}

#[test]
fn link_targets_normalize_whitespace_and_case() {
    assert_eq!(normalize_link_target("  Mneme   Kickoff "), "mneme kickoff");
    assert_eq!(normalize_link_target("mneme kickoff"), "mneme kickoff");
}
