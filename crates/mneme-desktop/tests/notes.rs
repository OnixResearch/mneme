//! Vault navigation, note creation, and derived link behavior over real
//! workspaces, working files, and committed sources.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by assertion, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope")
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

fn write_note(root: &std::path::Path, path: &str, source: &str) {
    mneme_store::payload::publish_working_file(root, path, source.as_bytes())
        .expect("working file");
}

fn test_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace")
}

fn document_source(root: &std::path::Path, document: mneme_core::RecordId) -> mneme_core::RecordId {
    let mut workspace = test_workspace(root);
    mneme_doc::Documents::new(&mut workspace)
        .document(document)
        .expect("document")
        .source
        .source
}

fn forget_source(root: &std::path::Path, scope: mneme_core::ScopeId, source: mneme_core::RecordId) {
    let mut workspace = test_workspace(root);
    let base = workspace.current_revision().expect("base");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope,
            base_revision: base,
            idempotency_key: format!("notes-forget-{}", source.to_hex()),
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
        .expect("forget source");
}

#[test]
fn vault_lists_created_notes_deterministically_and_marks_drafts() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    vault
        .create_note("beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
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
    vault(temp.path())
        .create_note("Cedar note", mneme_notes::Format::AsciiDoc)
        .expect("cedar");
    mneme_desktop::notes::Vault::open(temp.path(), "ui-test", other_scope())
        .create_note("Birch note", mneme_notes::Format::AsciiDoc)
        .expect("birch");
    let listing = vault(temp.path()).notes().expect("notes");
    assert_eq!(listing.notes.len(), 1);
    assert_eq!(listing.notes[0].title, "Cedar note");
}

#[test]
fn markdown_notes_are_created_linked_and_renamed_within_their_format() {
    let temp = workspace();
    let vault = vault(temp.path());
    let garden = vault
        .create_note("Garden plan", mneme_notes::Format::Markdown)
        .expect("garden");
    let seeds = vault
        .create_note("Seed list", mneme_notes::Format::AsciiDoc)
        .expect("seeds");
    let mut controller = vault.open_note(garden).expect("open garden");
    assert_eq!(controller.state().path, "garden-plan.md");
    assert_eq!(controller.draft_source(), "# Garden plan\n\n");
    controller
        .set_draft(
            "# Garden plan\n\nSow [[Seed list]] and [[Paris, France]].\n\n```\n[[Fenced]]\n```\n",
        )
        .expect("draft");
    controller.save_draft().expect("save garden");
    let index = vault.index().expect("index");
    assert_eq!(
        index.note(garden).map(|note| note.title.as_str()),
        Some("Garden plan"),
        "the engine reads the Markdown heading as the title"
    );
    let links = vault.links_for(garden).expect("links");
    let targets: Vec<_> = links
        .outgoing
        .iter()
        .map(|link| (link.target.as_str(), link.resolved))
        .collect();
    assert_eq!(
        targets,
        vec![("Seed list", Some(seeds)), ("Paris, France", None)],
        "a comma belongs to a Markdown target and fenced code holds no links"
    );
    let refused = vault.rename_note(
        garden,
        mneme_desktop::notes::creation::RenameRequest {
            title: "Garden plan",
            path: "garden-plan.adoc",
        },
    );
    assert!(
        matches!(&refused, Err(mneme_desktop::model::UiError::State(message)) if message.contains("Markdown")),
        "{refused:?}"
    );
    vault
        .rename_note(
            garden,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Garden",
                path: "plans/garden.md",
            },
        )
        .expect("rename within Markdown");
    assert_eq!(
        vault.index().expect("index").preferred_format(),
        mneme_notes::Format::AsciiDoc,
        "one of two notes is Markdown"
    );
}

#[test]
fn note_creation_refuses_collisions_and_invalid_titles_without_committing() {
    let temp = workspace();
    let vault = vault(temp.path());
    vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let records = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace")
    .snapshot()
    .expect("snapshot")
    .records
    .len();

    assert!(matches!(
        vault.create_note("Alpha", mneme_notes::Format::AsciiDoc),
        Err(mneme_desktop::model::UiError::Conflict(_))
    ));
    assert!(matches!(
        vault.create_note("", mneme_notes::Format::AsciiDoc),
        Err(mneme_desktop::model::UiError::State(_))
    ));
    assert!(matches!(
        vault.create_note("bad\u{7}title", mneme_notes::Format::AsciiDoc),
        Err(mneme_desktop::model::UiError::State(_))
    ));
    assert!(matches!(
        vault.create_note(&"x".repeat(201), mneme_notes::Format::AsciiDoc),
        Err(mneme_desktop::model::UiError::State(_))
    ));
    assert_eq!(
        mneme_store::Workspace::open(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults)
            )
        )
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
        vault.create_note("alpha!", mneme_notes::Format::AsciiDoc),
        Err(mneme_desktop::model::UiError::Conflict(_))
    ));
}

#[test]
fn converted_note_creation_refuses_collisions_and_preserves_exact_bytes() {
    let temp = workspace();
    let vault = vault(temp.path());
    let mut workspace = test_workspace(temp.path());
    let path = "team/plan.md";
    let original = "# Team plan\r\n\r\nAn existing draft.";
    write_note(temp.path(), path, original);
    let base = workspace.current_revision().expect("base");

    for source in ["# Team plan\n\nConverted text.\n", original] {
        let collision = vault.commit_source(mneme_desktop::notes::creation::SourceAtPath {
            title: "Team plan",
            path,
            text: source,
        });
        assert!(matches!(
            collision,
            Err(mneme_desktop::model::UiError::Conflict(_))
        ));
    }
    assert_eq!(workspace.current_revision().expect("head"), base);
    assert_eq!(
        mneme_store::payload::read_working_file(temp.path(), path).expect("working file"),
        Some(original.as_bytes().to_vec())
    );

    let new_path = "team/plan-copy.md";
    let document = vault
        .commit_source(mneme_desktop::notes::creation::SourceAtPath {
            title: "Team plan",
            path: new_path,
            text: original,
        })
        .expect("create at unoccupied path");
    assert_eq!(
        mneme_doc::Documents::new(&mut workspace)
            .source_bytes(document)
            .expect("source"),
        original.as_bytes()
    );
    assert_eq!(
        mneme_store::payload::read_working_file(temp.path(), new_path).expect("working file"),
        Some(original.as_bytes().to_vec())
    );
    let intents = workspace.publication_intents().expect("publication state");
    assert_eq!(intents.len(), 1, "expected a single recorded publication");
    let publication = intents.first().expect("recorded publication");
    assert_eq!(publication.path, new_path);
    assert_eq!(publication.state, mneme_store::PublicationState::Published);
}

#[test]
fn links_and_backlinks_come_from_committed_sources_only() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let beta = vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    let gamma = vault
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("gamma");
    let delta = vault
        .create_note("Delta", mneme_notes::Format::AsciiDoc)
        .expect("delta");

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
    vault
        .create_note("Duplicate", mneme_notes::Format::AsciiDoc)
        .expect("first");
    // A second committed document with the same title at another path.
    write_note(
        temp.path(),
        "notes/second.adoc",
        "= Duplicate\n\nsecond body\n",
    );
    let base = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace")
    .current_revision()
    .expect("base");
    let mut workspace = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("reopen");
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "second".to_owned(),
            document_id: None,
            path: "notes/second.adoc".to_owned(),
            title: Some("Duplicate".to_owned()),
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
        })
        .expect("second document");
    let linker = vault
        .create_note("Linker", mneme_notes::Format::AsciiDoc)
        .expect("linker");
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
        Some(mneme_notes::linking::LinkProblem::Ambiguous)
    );
}

#[test]
fn oversized_sources_are_skipped_and_labeled() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let mut huge = format!(
        "= Huge\n\n{}\n[[Alpha]]\n",
        "x".repeat(mneme_notes::vault::INDEX_SOURCE_LIMIT)
    );
    huge.truncate(mneme_notes::vault::INDEX_SOURCE_LIMIT + 64);
    write_note(temp.path(), "huge.adoc", &huge);
    let base = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace")
    .current_revision()
    .expect("base");
    let mut workspace = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("reopen");
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "huge".to_owned(),
            document_id: None,
            path: "huge.adoc".to_owned(),
            title: Some("Huge".to_owned()),
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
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
    let alpha = cedar
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let out = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", other_scope());
    let beta = out
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    assert!(matches!(
        cedar.links_for(beta),
        Err(mneme_desktop::model::UiError::Denied)
    ));
    assert!(matches!(
        cedar.open_note(beta),
        Err(mneme_desktop::model::UiError::Denied)
    ));
    let alpha_links = cedar.links_for(alpha).expect("alpha links");
    assert!(alpha_links.outgoing.is_empty());
    assert!(alpha_links.backlinks.is_empty());
}

#[test]
fn rename_preserves_identity_source_and_working_file() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let original = vault.open_note(alpha).expect("open").state().source.clone();
    let change = vault
        .rename_note(
            alpha,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Renamed note",
                path: "notes/renamed.adoc",
            },
        )
        .expect("rename");
    assert_eq!(change.document, alpha);
    assert_eq!(change.title, "Renamed note");
    assert_eq!(change.path, "notes/renamed.adoc");
    let controller = vault.open_note(alpha).expect("reopen");
    assert_eq!(controller.state().title, "Renamed note");
    assert_eq!(controller.state().path, "notes/renamed.adoc");
    assert_eq!(controller.state().source, original);
    assert_eq!(
        std::fs::read(temp.path().join("working/notes/renamed.adoc")).expect("new working file"),
        original.as_bytes()
    );
    assert!(!temp.path().join("working/alpha.adoc").exists());

    // Unchanged title and path is not a new revision.
    assert!(matches!(
        vault.rename_note(
            alpha,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Renamed note",
                path: "notes/renamed.adoc",
            },
        ),
        Err(mneme_desktop::model::UiError::State(_))
    ));
    assert!(matches!(
        vault.rename_note(
            alpha,
            mneme_desktop::notes::creation::RenameRequest {
                title: "   ",
                path: "notes/renamed.adoc",
            },
        ),
        Err(mneme_desktop::model::UiError::State(_))
    ));
}

#[test]
fn archive_and_restore_are_reversible_path_moves() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let source = vault.open_note(alpha).expect("open").state().source.clone();
    let archived = vault.archive_note(alpha).expect("archive");
    assert_eq!(archived.document, alpha);
    assert_eq!(archived.path, "archive/alpha.adoc");
    assert!(mneme_notes::linking::is_archived_path(&archived.path));
    assert_eq!(
        vault
            .open_note(alpha)
            .expect("archived view")
            .state()
            .source,
        source
    );
    assert!(matches!(
        vault.archive_note(alpha),
        Err(mneme_desktop::model::UiError::State(_))
    ));

    let restored = vault.restore_note(alpha).expect("restore");
    assert_eq!(restored.document, alpha);
    assert_eq!(restored.path, "alpha.adoc");
    assert!(!mneme_notes::linking::is_archived_path(&restored.path));
    assert!(matches!(
        vault.restore_note(alpha),
        Err(mneme_desktop::model::UiError::State(_))
    ));
}

#[test]
fn archive_collision_is_refused_without_overwriting() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let beta = vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    vault
        .rename_note(
            beta,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Beta",
                path: "archive/alpha.adoc",
            },
        )
        .expect("beta occupies archive path");
    assert!(matches!(
        vault.archive_note(alpha),
        Err(mneme_desktop::model::UiError::Conflict(_))
    ));
    let beta_source = vault.open_note(beta).expect("beta").state().source.clone();
    assert_eq!(
        std::fs::read(temp.path().join("working/archive/alpha.adoc")).expect("beta file"),
        beta_source.as_bytes()
    );
}

#[test]
fn search_matches_title_path_and_committed_source_lines() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let mut controller = vault.open_note(alpha).expect("open");
    controller
        .set_draft("= Alpha\n\nThe quick brown fox jumps.\n")
        .expect("draft");
    controller.save_draft().expect("save");

    let title = vault.search_notes("alpha", 20).expect("title search");
    assert_eq!(title.hits.len(), 1);
    assert_eq!(title.hits[0].kind, mneme_notes::search::MatchKind::Title);
    assert!(title.exhaustive);

    let path = vault.search_notes("alpha.adoc", 20).expect("path search");
    assert_eq!(path.hits[0].kind, mneme_notes::search::MatchKind::Path);

    let source = vault
        .search_notes("quick brown", 20)
        .expect("source search");
    assert_eq!(source.hits.len(), 1);
    assert_eq!(source.hits[0].kind, mneme_notes::search::MatchKind::Source);
    assert!(source.hits[0].lines[0].text.contains("quick brown"));

    let none = vault.search_notes("zzz-not-present", 20).expect("no hit");
    assert!(none.hits.is_empty());
    assert!(none.exhaustive);
    assert!(matches!(
        vault.search_notes(" ", 20),
        Err(mneme_desktop::model::UiError::State(_))
    ));
    assert!(matches!(
        vault.search_notes(&"q".repeat(201), 20),
        Err(mneme_desktop::model::UiError::State(_))
    ));
}

#[test]
fn search_bounds_are_labeled_and_oversized_sources_are_skipped() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let mut controller = vault.open_note(alpha).expect("open");
    controller
        .set_draft("= Alpha\n\nquick match\n")
        .expect("draft");
    controller.save_draft().expect("save");
    let beta = vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    let mut controller = vault.open_note(beta).expect("open beta");
    controller
        .set_draft("= Beta\n\nquick match too\n")
        .expect("draft");
    controller.save_draft().expect("save");

    let limited = vault.search_notes("quick", 1).expect("limited");
    assert_eq!(limited.hits.len(), 1);
    assert!(limited.truncated);
    assert!(!limited.exhaustive);

    let mut huge = format!(
        "= Huge\n\n{}\nquick\n",
        "x".repeat(mneme_notes::vault::INDEX_SOURCE_LIMIT)
    );
    huge.truncate(mneme_notes::vault::INDEX_SOURCE_LIMIT + 64);
    write_note(temp.path(), "huge.adoc", &huge);
    let base = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace")
    .current_revision()
    .expect("base");
    let mut workspace = mneme_store::Workspace::open(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("reopen");
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "huge-search".to_owned(),
            document_id: None,
            path: "huge.adoc".to_owned(),
            title: Some("Huge".to_owned()),
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
        })
        .expect("huge document");
    let search = vault.search_notes("quick", 20).expect("bounded search");
    assert_eq!(search.hits.len(), 2);
    assert!(search.skipped.iter().any(|line| line.contains("Huge")));
    assert!(!search.exhaustive);
}

#[test]
fn a_draft_behind_an_unrelated_commit_can_still_be_saved() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let mut controller = vault.open_note(alpha).expect("open alpha");
    let unchanged = controller.state().source.clone();
    controller
        .set_draft(unchanged)
        .expect("unchanged text creates no draft");
    assert!(
        controller.state().draft.is_none(),
        "a click that does not change the text must not create a draft"
    );
    vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    controller
        .set_draft("= Alpha\n\nnew words\n")
        .expect("draft");
    assert!(controller.draft_behind().expect("head").is_some());
    let outcome = controller.save_draft().expect("save after a rebase");
    assert!(outcome.status.starts_with("committed"), "{outcome:?}");
    assert_eq!(
        vault.open_note(alpha).expect("reopen").state().source,
        "= Alpha\n\nnew words\n"
    );
}

#[test]
fn a_second_archive_moves_the_committed_path() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    assert_eq!(
        vault.archive_note(alpha).expect("archive").path,
        "archive/alpha.adoc"
    );
    assert_eq!(
        vault.restore_note(alpha).expect("restore").path,
        "alpha.adoc"
    );
    let second = vault.archive_note(alpha).expect("second archive");
    assert_eq!(second.path, "archive/alpha.adoc");
    assert_eq!(
        vault.open_note(alpha).expect("archived view").state().path,
        "archive/alpha.adoc",
        "a repeated archive is a new command, not a replay"
    );
    assert!(!temp.path().join("working/alpha.adoc").exists());
    assert!(temp.path().join("working/archive/alpha.adoc").exists());
}

#[test]
fn a_title_can_be_created_again_after_its_note_moved() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("gamma");
    vault.archive_note(alpha).expect("archive gamma");
    let recreated = vault
        .create_note("Gamma", mneme_notes::Format::AsciiDoc)
        .expect("re-create gamma");
    assert_ne!(recreated, alpha);
    assert_eq!(
        vault.open_note(recreated).expect("open").state().path,
        "gamma.adoc"
    );
    assert_eq!(
        vault.open_note(alpha).expect("archived view").state().path,
        "archive/gamma.adoc"
    );
    assert_eq!(vault.notes().expect("notes").total, 2);
}

#[test]
fn a_forgotten_note_leaves_the_vault() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    vault
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    assert_eq!(vault.notes().expect("notes").total, 2);
    let source = document_source(temp.path(), alpha);
    forget_source(temp.path(), scope(), source);
    let listing = vault.notes().expect("notes after forget");
    assert_eq!(listing.total, 1);
    assert!(listing.notes.iter().all(|note| note.document != alpha));
    assert!(vault.open_note(alpha).is_err());
}

/// Commit \`source\` as the note's text.
fn save(vault: &mneme_desktop::notes::Vault, document: mneme_core::RecordId, source: &str) {
    let mut controller = vault.open_note(document).expect("open");
    controller.set_draft(source).expect("draft");
    controller.save_draft().expect("save");
}

fn committed(vault: &mneme_desktop::notes::Vault, document: mneme_core::RecordId) -> String {
    vault
        .open_note(document)
        .expect("open")
        .draft_source()
        .to_owned()
}

#[test]
fn renaming_a_note_points_every_link_at_its_new_title_in_one_revision() {
    let temp = workspace();
    let vault = vault(temp.path());
    let seeds = vault
        .create_note("Seed list", mneme_notes::Format::Markdown)
        .expect("seeds");
    let garden = vault
        .create_note("Garden plan", mneme_notes::Format::Markdown)
        .expect("garden");
    let journal = vault
        .create_note("Journal", mneme_notes::Format::AsciiDoc)
        .expect("journal");
    save(
        &vault,
        garden,
        "# Garden plan\n\nSow [[Seed list#Beans|beans]] and [[seed-list.md]].\n\n`[[Seed list]]` stays code.\n",
    );
    save(
        &vault,
        journal,
        "= Journal\n\nSee [[Seed list]] and [[Garden plan]].\n",
    );
    save(
        &vault,
        seeds,
        "# Seed list\n\nSee [[Seed list#Peas]] here.\n",
    );
    let change = vault
        .rename_note(
            seeds,
            mneme_desktop::notes::creation::RenameRequest {
                title: "Seeds",
                path: "seeds.md",
            },
        )
        .expect("rename");
    assert_eq!(change.relinked, 2, "the two other notes that link to it");
    assert_eq!(
        committed(&vault, garden),
        "# Garden plan\n\nSow [[Seeds#Beans|beans]] and [[Seeds]].\n\n`[[Seed list]]` stays code.\n",
        "headings and aliases are kept; code is not a link"
    );
    assert_eq!(
        committed(&vault, journal),
        "= Journal\n\nSee [[Seeds]] and [[Garden plan]].\n"
    );
    assert_eq!(
        test_workspace(temp.path())
            .current_revision()
            .expect("revision"),
        change.revision,
        "the move and the link updates are one revision"
    );
    let links = vault.links_for(seeds).expect("links");
    let mut backlinks: Vec<_> = links.backlinks.iter().map(|note| note.document).collect();
    backlinks.sort();
    let mut expected = vec![garden, journal];
    expected.sort();
    assert_eq!(
        backlinks, expected,
        "every other note's link still resolves; the note's link to itself keeps its text"
    );
    let unchanged = vault.archive_note(garden).expect("archive garden");
    assert_eq!(unchanged.relinked, 0, "no note links to the garden by path");
}

#[test]
fn deleting_a_note_forgets_it_and_its_working_file() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::Markdown)
        .expect("alpha");
    vault
        .create_note("Beta", mneme_notes::Format::Markdown)
        .expect("beta");
    let working = mneme_store::payload::working_directory(temp.path())
        .expect("working directory")
        .join("alpha.md");
    assert!(working.exists());
    vault.delete_note(alpha).expect("delete");
    let listing = vault.notes().expect("notes");
    assert_eq!(listing.total, 1);
    assert!(listing.notes.iter().all(|note| note.document != alpha));
    assert!(vault.open_note(alpha).is_err());
    assert!(!working.exists(), "the working file is purged");
    assert!(vault.delete_note(alpha).is_err(), "a deleted note is gone");
}

#[test]
fn setting_another_notes_property_commits_it_unless_it_has_a_draft() {
    let temp = workspace();
    let vault = vault(temp.path());
    let beds = vault
        .create_note("Beds", mneme_notes::Format::Markdown)
        .expect("beds");
    save(&vault, beds, "---\nstatus: todo\n---\n# Beds\n");
    assert_eq!(
        vault.set_property(beds, "status", "done").expect("set"),
        "Beds"
    );
    assert_eq!(committed(&vault, beds), "---\nstatus: done\n---\n# Beds\n");
    let index = vault.index().expect("index");
    assert_eq!(
        index
            .properties(beds)
            .iter()
            .map(|property| (property.name.as_str(), property.value.as_str()))
            .collect::<Vec<_>>(),
        vec![("status", "done")]
    );
    let mut controller = vault.open_note(beds).expect("open");
    controller
        .set_draft("---\nstatus: done\n---\n# Beds\n\nUnsaved words.\n")
        .expect("draft");
    let refused = vault.set_property(beds, "status", "todo");
    assert!(
        matches!(&refused, Err(mneme_desktop::model::UiError::State(message)) if message.contains("unsaved changes")),
        "{refused:?}"
    );
    let source = vault.open_note(beds).expect("open").state().source.clone();
    assert_eq!(
        source, "---\nstatus: done\n---\n# Beds\n",
        "nothing is committed over the draft"
    );
}

#[test]
fn scans_never_read_out_of_scope_sources() {
    let temp = workspace();
    let cedar = vault(temp.path());
    let alpha = cedar
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let birch = mneme_desktop::notes::Vault::open(temp.path(), "ui-test", other_scope());
    let beta = birch
        .create_note("Beta", mneme_notes::Format::AsciiDoc)
        .expect("beta");
    let source = document_source(temp.path(), beta);
    forget_source(temp.path(), other_scope(), source);

    let links = cedar.links_for(alpha).expect("alpha links");
    assert_eq!(links.total_in_scope, 1);
    assert!(links.skipped.is_empty(), "{:?}", links.skipped);
    assert!(links.exhaustive);
    let search = cedar.search_notes("Alpha", 20).expect("search");
    assert_eq!(search.scanned, 1);
    assert!(search.skipped.is_empty(), "{:?}", search.skipped);
    assert!(search.exhaustive);
}

#[test]
fn draft_link_resolution_uses_the_whole_committed_scope() {
    let temp = workspace();
    let vault = vault(temp.path());
    let alpha = vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    assert_eq!(
        vault.resolve_draft_link(" ALPHA ").expect("resolved title"),
        mneme_notes::linking::Resolution::Resolved(alpha)
    );
    assert_eq!(
        vault
            .resolve_draft_link("alpha.adoc")
            .expect("resolved path"),
        mneme_notes::linking::Resolution::Resolved(alpha)
    );
    assert_eq!(
        vault
            .resolve_draft_link("missing note")
            .expect("unresolved"),
        mneme_notes::linking::Resolution::Unresolved
    );
    write_note(temp.path(), "notes/second.adoc", "= Alpha\n\nsecond body\n");
    let base = test_workspace(temp.path())
        .current_revision()
        .expect("base");
    let mut workspace = test_workspace(temp.path());
    mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "second-alpha".to_owned(),
            document_id: None,
            path: "notes/second.adoc".to_owned(),
            title: Some("Alpha".to_owned()),
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
        })
        .expect("second document");
    assert_eq!(
        vault.resolve_draft_link("alpha").expect("ambiguous"),
        mneme_notes::linking::Resolution::Ambiguous
    );
    assert_eq!(
        vault
            .resolve_draft_link("notes/second")
            .expect("resolved path"),
        mneme_notes::linking::Resolution::Resolved(
            vault
                .notes()
                .expect("notes")
                .notes
                .iter()
                .find(|note| note.path == "notes/second.adoc")
                .expect("second note")
                .document
        )
    );
}

#[test]
fn a_folder_vault_imports_files_in_place_and_follows_external_edits() {
    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path().join("garden");
    std::fs::create_dir_all(folder.join("beds")).expect("folder");
    std::fs::create_dir_all(folder.join(".obsidian")).expect("settings");
    std::fs::write(folder.join("Seed List.md"), "Peas and kale.\n").expect("seeds");
    std::fs::write(
        folder.join("beds/north.md"),
        "---\ntitle: North bed\n---\nSow [[Seed List]].\n",
    )
    .expect("north");
    std::fs::write(folder.join(".obsidian/workspace.md"), "# Hidden\n").expect("hidden");
    std::fs::write(folder.join("photo.png"), b"png").expect("image");

    let vault =
        mneme_desktop::notes::Vault::ensure_folder(&folder, "ui-test", scope()).expect("open");
    assert_eq!(vault.folder(), Some(folder.canonicalize().expect("folder")));
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("first sync");
    assert_eq!((first.added, first.changed, first.failed.len()), (2, 0, 0));
    let listing = vault.notes().expect("notes");
    let titles: Vec<&str> = listing
        .notes
        .iter()
        .map(|note| note.title.as_str())
        .collect();
    assert_eq!(
        titles,
        vec!["North bed", "Seed List"],
        "a hidden file is not a note and a note without a title is named by its file"
    );
    let north = listing.notes[0].document;
    let links = vault.links_for(north).expect("links");
    assert_eq!(links.outgoing[0].resolved, Some(listing.notes[1].document));

    let settled = vault.sync_folder(&first.scan).expect("settled sync");
    assert_eq!((settled.added, settled.changed), (0, 0));
    assert_eq!(settled.summary(), None);

    std::fs::write(
        folder.join("beds/north.md"),
        "---\ntitle: North bed\n---\nSow beans.\n",
    )
    .expect("external edit");
    std::fs::write(folder.join("beds/south.md"), "# South bed\n").expect("new file");
    std::fs::remove_file(folder.join("Seed List.md")).expect("delete");
    let edited = vault.sync_folder(&settled.scan).expect("edited sync");
    assert_eq!((edited.added, edited.changed), (1, 1));
    assert_eq!(
        edited
            .missing
            .iter()
            .map(|file| file.path())
            .collect::<Vec<_>>(),
        ["Seed List.md"]
    );
    assert_eq!(
        vault.open_note(north).expect("north").state().source,
        "---\ntitle: North bed\n---\nSow beans.\n",
        "the external edit is the note's committed source"
    );

    let mut controller = vault.open_note(north).expect("open north");
    controller
        .set_draft("---\ntitle: North bed\n---\nSow beans and peas.\n")
        .expect("draft");
    controller.save_draft().expect("save");
    assert_eq!(
        std::fs::read_to_string(folder.join("beds/north.md")).expect("published"),
        "---\ntitle: North bed\n---\nSow beans and peas.\n",
        "a save writes the file in place"
    );
    let after_save = vault.sync_folder(&edited.scan).expect("sync after save");
    assert_eq!(
        (after_save.added, after_save.changed),
        (0, 0),
        "Mneme's own write is not imported again"
    );
    vault
        .create_note("Harvest", mneme_notes::Format::Markdown)
        .expect("create");
    assert_eq!(
        std::fs::read_to_string(folder.join("harvest.md")).expect("created"),
        "# Harvest\n\n"
    );
}

#[test]
fn replacing_all_of_a_one_line_source_reviews_and_publishes_empty_text() {
    let temp = tempfile::tempdir().expect("folder");
    let vault = replacement_folder(temp.path(), &[("one.md", "obsolete")]);
    assert_terminal_replacement(&vault, temp.path(), &[("one.md", 1, "", "")]);
}

#[test]
fn replacement_reviews_and_commits_every_changed_line_in_a_mixed_batch() {
    let temp = tempfile::tempdir().expect("folder");
    let vault = replacement_folder(
        temp.path(),
        &[
            ("lf.md", "# LF\nobsolete"),
            ("crlf.md", "# CRLF\r\nobsolete"),
            ("ordinary.md", "# Ordinary\r\nobsolete item\r\n"),
        ],
    );
    assert_terminal_replacement(
        &vault,
        temp.path(),
        &[
            ("lf.md", 2, "", "# LF\n"),
            ("crlf.md", 2, "", "# CRLF\r\n"),
            ("ordinary.md", 2, " item", "# Ordinary\r\n item\r\n"),
        ],
    );
}

fn replacement_folder(
    folder: &std::path::Path,
    files: &[(&str, &str)],
) -> mneme_desktop::notes::Vault {
    for (path, text) in files {
        std::fs::write(folder.join(path), text).expect("file");
    }
    let vault = mneme_desktop::notes::Vault::ensure_folder(folder, "ui-test", scope())
        .expect("open folder");
    let report = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("sync");
    assert_eq!(report.added, files.len());
    vault
}

fn assert_terminal_replacement(
    vault: &mneme_desktop::notes::Vault,
    folder: &std::path::Path,
    expected: &[(&str, usize, &str, &str)],
) {
    let preview = vault
        .preview_replace(mneme_desktop::notes::replace::PreviewRequest {
            query: "obsolete",
            find: "obsolete",
            replacement: "",
        })
        .expect("preview");
    assert_eq!(preview.changes.len(), expected.len());
    for (path, line, after, _) in expected {
        let change = preview
            .changes
            .iter()
            .find(|change| change.path == *path)
            .expect("reviewed change");
        assert_eq!((change.line, change.after.as_str()), (*line, *after));
        assert_eq!(change.before, format!("obsolete{after}"));
    }
    let revision = vault
        .commit_replace(&preview)
        .expect("commit reviewed replacement");
    let index = vault.index().expect("index");
    assert_eq!(index.key().revision, revision);
    for (path, _, _, source) in expected {
        let document = index.at_path(path).expect("note").document;
        assert_eq!(index.source(document), Some(*source));
        assert_eq!(
            std::fs::read_to_string(folder.join(path)).expect("published"),
            *source
        );
    }
}

#[test]
fn an_updated_copy_cannot_be_discarded_from_an_old_comparison() {
    let (temp, vault, review) = reviewed_conflict();
    let changed = "# Beds\nOther version 2 with new work.\n";
    std::fs::write(temp.path().join(review.copy()), changed).expect("updated copy");
    let refusal = vault
        .settle_conflict(
            &review,
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        )
        .expect_err("must refuse the previous comparison");
    assert!(matches!(
        refusal,
        mneme_desktop::model::UiError::Conflict(_)
    ));
    assert_conflict_files(
        temp.path(),
        review.copy(),
        "# Beds\nLocal version.\n",
        changed,
    );
}

#[test]
fn accepting_the_other_version_refuses_changes_to_either_side() {
    for path in ["Beds.md", "Beds.sync-conflict-20260501-101010-ABCDEFG.md"] {
        let (temp, vault, review) = reviewed_conflict();
        let updated = "# Beds\nAn external editor saved new work.\n";
        std::fs::write(temp.path().join(path), updated).expect("edit");
        let refusal = vault
            .settle_conflict(&review, mneme_desktop::notes::folder::Resolution::UseOther)
            .expect_err("must refuse either side changing");
        assert!(matches!(
            refusal,
            mneme_desktop::model::UiError::Conflict(_)
        ));
        let original = if path == "Beds.md" {
            updated
        } else {
            "# Beds\nLocal version.\n"
        };
        let copy = if path == review.copy() {
            updated
        } else {
            "# Beds\nOther version.\n"
        };
        assert_conflict_files(temp.path(), review.copy(), original, copy);
        let index = vault.index().expect("index");
        let note = index.at_path("Beds.md").expect("original note");
        assert_eq!(
            index.source(note.document),
            Some("# Beds\nLocal version.\n")
        );
    }
}

#[test]
fn restoring_the_same_bytes_does_not_restore_the_reviewed_revision() {
    let (temp, vault, review) = reviewed_conflict();
    let file = temp.path().join("Beds.md");
    for text in ["# Beds\nChanged.\n", "# Beds\nLocal version.\n"] {
        std::fs::write(&file, text).expect("editor save");
        let report = vault
            .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
            .expect("sync");
        assert_eq!(report.changed, 1);
    }
    let refusal = vault
        .settle_conflict(&review, mneme_desktop::notes::folder::Resolution::UseOther)
        .expect_err("the reviewed original revision changed");
    assert!(matches!(
        refusal,
        mneme_desktop::model::UiError::Conflict(_)
    ));
    assert_conflict_files(
        temp.path(),
        review.copy(),
        "# Beds\nLocal version.\n",
        "# Beds\nOther version.\n",
    );
}

fn reviewed_conflict() -> (
    tempfile::TempDir,
    mneme_desktop::notes::Vault,
    mneme_desktop::notes::folder::ConflictReview,
) {
    let temp = tempfile::tempdir().expect("folder");
    let copy = "Beds.sync-conflict-20260501-101010-ABCDEFG.md";
    std::fs::write(temp.path().join("Beds.md"), "# Beds\nLocal version.\n").expect("original");
    std::fs::write(temp.path().join(copy), "# Beds\nOther version.\n").expect("copy");
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(temp.path(), "ui-test", scope()).expect("open");
    let report = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("sync");
    let review = report
        .conflicts
        .first()
        .and_then(mneme_desktop::notes::folder::Conflicted::review)
        .expect("reviewed comparison")
        .clone();
    (temp, vault, review)
}

fn assert_conflict_files(
    folder: &std::path::Path,
    copy: &str,
    original_text: &str,
    copy_text: &str,
) {
    assert_eq!(
        std::fs::read_to_string(folder.join("Beds.md")).expect("original bytes"),
        original_text
    );
    assert_eq!(
        std::fs::read_to_string(folder.join(copy)).expect("copy bytes"),
        copy_text
    );
}

#[test]
fn copies_a_sync_tool_left_are_compared_and_settled() {
    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path().join("garden");
    std::fs::create_dir_all(&folder).expect("folder");
    let syncthing = "Beds.sync-conflict-20260501-101010-ABCDEFG.md";
    let nextcloud = "Fence (conflicted copy 2026-05-01 101010).md";
    let dropbox = "Paths (Ann's conflicted copy 2026-05-01).md";
    for (path, text) in [
        ("Beds.md", "# Beds\n\nPeas.\nKale.\n"),
        (syncthing, "# Beds\n\nBeans.\nKale.\n"),
        ("Fence.md", "# Fence\n"),
        (nextcloud, "# Fence\n\nOak.\n"),
        ("Paths.md", "# Paths\n"),
        (dropbox, "# Paths\n\nGravel.\n"),
        (
            "Plan.md",
            "# Plan\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n",
        ),
    ] {
        std::fs::write(folder.join(path), text).expect("file");
    }
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(&folder, "ui-test", scope()).expect("open");
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("first sync");
    assert_eq!(first.added, 4, "the copies are not imported as notes");
    let copies: Vec<(&str, &str)> = first
        .conflicts
        .iter()
        .map(|item| (item.conflict.copy.as_str(), item.conflict.original.as_str()))
        .collect();
    assert_eq!(
        copies,
        vec![
            (syncthing, "Beds.md"),
            (nextcloud, "Fence.md"),
            (dropbox, "Paths.md")
        ]
    );
    let changed: Vec<(mneme_notes::vault::sync::Change, &str)> = first.conflicts[0]
        .comparison
        .as_ref()
        .expect("compared")
        .iter()
        .filter(|line| line.change != mneme_notes::vault::sync::Change::Kept)
        .map(|line| (line.change, line.text.as_str()))
        .collect();
    assert_eq!(
        changed,
        vec![
            (mneme_notes::vault::sync::Change::Removed, "Peas."),
            (mneme_notes::vault::sync::Change::Added, "Beans."),
        ]
    );
    let index = vault.index().expect("index");
    let unmerged: Vec<&str> = index
        .unmerged()
        .into_iter()
        .map(|note| note.title.as_str())
        .collect();
    assert_eq!(unmerged, vec!["Plan"]);

    let beds = index.at_path("Beds.md").expect("beds").document;
    let mut drafted = vault.open_note(beds).expect("open beds");
    drafted.set_draft("# Beds\n\nUnsaved.\n").expect("draft");
    assert!(
        vault
            .settle_conflict(
                first.conflicts[0].review().expect("reviewed beds"),
                mneme_desktop::notes::folder::Resolution::UseOther
            )
            .is_err(),
        "a note with unsaved changes is not replaced"
    );
    assert!(folder.join(syncthing).exists());
    drafted
        .discard_draft()
        .expect("draft ownership was preserved");
    drop(drafted);

    vault
        .settle_conflict(
            first.conflicts[0].review().expect("reviewed beds"),
            mneme_desktop::notes::folder::Resolution::UseOther,
        )
        .expect("use the other version");
    assert_eq!(
        vault.open_note(beds).expect("beds").state().source,
        "# Beds\n\nBeans.\nKale.\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("Beds.md")).expect("published"),
        "# Beds\n\nBeans.\nKale.\n"
    );
    assert!(!folder.join(syncthing).exists());
    vault
        .settle_conflict(
            first.conflicts[1].review().expect("reviewed fence"),
            mneme_desktop::notes::folder::Resolution::KeepCurrent,
        )
        .expect("keep this version");
    assert!(!folder.join(nextcloud).exists());
    assert_eq!(
        std::fs::read_to_string(folder.join("Fence.md")).expect("kept"),
        "# Fence\n"
    );
    vault
        .settle_conflict(
            first.conflicts[2].review().expect("reviewed paths"),
            mneme_desktop::notes::folder::Resolution::KeepBoth,
        )
        .expect("keep both");
    assert!(!folder.join(dropbox).exists());
    assert_eq!(
        std::fs::read_to_string(folder.join("Paths (other version).md")).expect("renamed"),
        "# Paths\n\nGravel.\n"
    );
    let next = vault.sync_folder(&first.scan).expect("next sync");
    assert!(next.conflicts.is_empty());
    assert_eq!(
        (next.added, next.changed),
        (1, 0),
        "the kept copy becomes a note of its own"
    );

    assert_eq!(
        std::fs::read_to_string(folder.join(".gitignore")).expect("gitignore"),
        "/.mneme\n"
    );
    assert!(vault.ignore_workspace().expect("again").is_empty());
}

#[test]
fn a_missing_file_can_be_restored_without_a_revision_and_forgetting_blocks_replay() {
    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path();
    let path = folder.join("Seed List.md");
    let original = "# Seeds\r\n\r\nPeas and kale.\r\n";
    std::fs::write(&path, original).expect("file");
    let vault =
        mneme_desktop::notes::Vault::ensure_folder(folder, "ui-test", scope()).expect("vault");
    let first = vault
        .sync_folder(&mneme_desktop::notes::folder::Scan::empty())
        .expect("import");
    std::fs::remove_file(&path).expect("missing");
    let report = vault.sync_folder(&first.scan).expect("list missing");
    let file = report.missing.first().expect("missing file");
    let before = vault
        .open_note(file.document())
        .expect("committed note")
        .state()
        .revision;
    vault.restore_missing_file(file).expect("restored");
    assert_eq!(std::fs::read(&path).expect("bytes"), original.as_bytes());
    assert_eq!(
        vault
            .open_note(file.document())
            .expect("same note")
            .state()
            .revision,
        before
    );

    std::fs::write(&path, "# Another editor's note\n").expect("returned");
    assert!(vault.restore_missing_file(file).is_err());
    assert!(vault.forget_missing_file(file).is_err());
    assert_eq!(
        std::fs::read_to_string(&path).expect("untouched"),
        "# Another editor's note\n"
    );
    std::fs::remove_file(&path).expect("missing again");
    vault.forget_missing_file(file).expect("forget");
    assert!(vault.open_note(file.document()).is_err());
    std::fs::write(&path, original).expect("old replica");
    let replay = vault.sync_folder(&report.scan).expect("compare replica");
    assert_eq!(replay.added, 0);
    assert!(vault.notes().expect("listing").notes.is_empty());
}

#[test]
fn a_cloud_warning_survives_one_unwritable_ignore_path() {
    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path().join("Dropbox").join("Notes");
    std::fs::create_dir_all(folder.join(".gitignore")).expect("directory");
    let vault = mneme_desktop::notes::Vault::ensure_folder(&folder, "ui-test", scope())
        .expect("open anyway");
    let warning = vault.folder_warning().expect("protection warning");
    assert!(warning.contains(".gitignore"));
    assert!(warning.contains("com.dropbox.ignored"));
    assert!(folder.join(".gitignore").is_dir());
    assert_eq!(
        std::fs::read_to_string(folder.join(".stignore")).expect("syncthing"),
        "/.mneme\n"
    );
}
