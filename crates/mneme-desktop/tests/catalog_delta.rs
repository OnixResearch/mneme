//! The vault keeps the note index it served last and updates it from the
//! records later commits changed: an unchanged revision reuses it, note
//! commits read only the notes they touched, and a forget or a missing cache
//! reads every note again. After every step the served index equals a full
//! build of a fresh catalog read.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by assertion, not a production path
#![allow(clippy::expect_used)]

use mneme_desktop::notes::IndexRefresh;

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn workspace() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp");
    mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    temp
}

fn vault(root: &std::path::Path) -> mneme_desktop::notes::Vault {
    mneme_desktop::notes::Vault::open(root, "ui-test", scope())
}

/// Refresh the vault's index and check it against a full build of a fresh
/// catalog read at the same revision.
fn refresh(vault: &mneme_desktop::notes::Vault) -> (mneme_notes::vault::NoteIndex, IndexRefresh) {
    let (index, refresh) = vault.refresh_index().expect("refresh index");
    let rebuilt = mneme_notes::vault::NoteIndex::build(vault.catalog().expect("catalog"));
    assert!(
        index == rebuilt,
        "{refresh:?} served an index that differs from a rebuild"
    );
    (index, refresh)
}

fn save(vault: &mneme_desktop::notes::Vault, document: mneme_core::RecordId, source: &str) {
    let mut controller = vault.open_note(document).expect("open note");
    controller.set_draft(source).expect("draft");
    controller.save_draft().expect("save");
}

fn updated(reread: Vec<mneme_core::RecordId>) -> IndexRefresh {
    IndexRefresh::Updated {
        reread,
        dropped: Vec::new(),
    }
}

#[test]
fn note_commits_update_the_cached_index_from_the_revision_delta() {
    let temp = workspace();
    let vault = vault(temp.path());
    let (empty, first) = refresh(&vault);
    assert!(matches!(first, IndexRefresh::Rebuilt(_)), "{first:?}");
    let (again, reused) = refresh(&vault);
    assert_eq!(reused, IndexRefresh::Cached);
    assert_eq!(again, empty);

    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    assert_eq!(refresh(&vault).1, updated(vec![alpha]));

    let beta = vault
        .create_note("Beta", mneme_notes::Format::Markdown)
        .expect("beta");
    assert_eq!(refresh(&vault).1, updated(vec![beta]));
    save(&vault, beta, "# Beta\n\nSee [[Gamma]] #seeds.\n");
    let (index, edited) = refresh(&vault);
    assert_eq!(edited, updated(vec![beta]));
    let gamma_link = |index: &mneme_notes::vault::NoteIndex| {
        index
            .links(beta)
            .expect("beta links")
            .outgoing
            .iter()
            .find(|link| link.target == "Gamma")
            .and_then(|link| link.resolved)
    };
    assert_eq!(gamma_link(&index), None);
    assert_eq!(index.note_tags(beta), ["seeds"]);

    // Renaming Alpha resolves Beta's dangling link without reading Beta again.
    vault
        .rename_note(
            alpha,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Gamma",
                path: "gamma.adoc",
            },
        )
        .expect("rename");
    let (index, renamed) = refresh(&vault);
    assert_eq!(renamed, updated(vec![alpha]));
    assert_eq!(gamma_link(&index), Some(alpha));
    let backlinks = index.links(alpha).expect("alpha links").backlinks;
    assert_eq!(
        backlinks
            .iter()
            .map(|note| note.document)
            .collect::<Vec<_>>(),
        vec![beta]
    );

    vault.archive_note(alpha).expect("archive");
    let (index, archived) = refresh(&vault);
    assert_eq!(archived, updated(vec![alpha]));
    assert_eq!(
        index.note(alpha).map(|note| note.path.as_str()),
        Some("archive/gamma.adoc")
    );
    vault.restore_note(alpha).expect("restore");
    assert_eq!(refresh(&vault).1, updated(vec![alpha]));

    // A note of another scope changes the revision but no note of this one.
    mneme_desktop::notes::Vault::open(
        temp.path(),
        "ui-test",
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope"),
    )
    .create_note("Birch note", mneme_notes::Format::AsciiDoc)
    .expect("birch");
    let (index, elsewhere) = refresh(&vault);
    assert_eq!(elsewhere, updated(Vec::new()));
    assert_eq!(index.total(), 2);

    // A draft lives outside the ledger: the revision is unchanged, so the
    // cached index is reused with the draft flag read again.
    let mut controller = vault.open_note(alpha).expect("open alpha");
    controller
        .set_draft("= Gamma\n\nunsaved words\n")
        .expect("draft");
    let (index, drafted) = refresh(&vault);
    assert_eq!(drafted, IndexRefresh::Cached);
    assert!(index.note(alpha).expect("alpha").pending_draft);
}

#[test]
fn forgetting_a_note_reads_every_note_again_and_never_serves_it() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    save(&vault, alpha, "= Alpha\n\nA forgettable aubergine.\n");
    let beta = vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    save(&vault, beta, "= Beta\n\nSee [[Alpha]].\n");
    let (index, _) = refresh(&vault);
    assert_eq!(index.links(alpha).expect("links").backlinks.len(), 1);

    vault.delete_note(alpha).expect("forget alpha");
    let (index, forgot) = refresh(&vault);
    assert!(matches!(forgot, IndexRefresh::Rebuilt(_)), "{forgot:?}");
    assert!(index.note(alpha).is_none());
    assert!(index.source(alpha).is_none());
    let search = mneme_notes::search::run(&index, "aubergine", 10).expect("search");
    assert!(
        search.hits.is_empty(),
        "a forgotten source is never searched"
    );
    assert_eq!(
        index
            .links(beta)
            .expect("beta links")
            .outgoing
            .iter()
            .map(|link| link.resolved)
            .collect::<Vec<_>>(),
        vec![None]
    );
    assert_eq!(refresh(&vault).1, IndexRefresh::Cached);
}

#[test]
fn a_vault_without_a_cached_index_reads_every_note_and_clones_share_one() {
    let temp = workspace();
    let vault = vault(temp.path());
    vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    refresh(&vault);
    let clone = vault.clone();
    assert_eq!(refresh(&clone).1, IndexRefresh::Cached);
    let fresh = self::vault(temp.path());
    assert_eq!(
        refresh(&fresh).1,
        IndexRefresh::Rebuilt("no index was cached".to_owned())
    );
}
