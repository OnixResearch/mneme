//! Draft, property, projection, and revalidation behavior over a real workspace.
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use mneme_core::{RecordId, RevisionId, ScopeClass, ScopeId, Timestamp, Value};
use mneme_desktop::model::{
    DraftStore, ProjectionId, Selection, UiError, UiIntent, WorkspaceController, preview_label,
    property_text,
};
use mneme_doc::{DocumentPolicy, Documents, ImportRequest, RenderConfig};
use mneme_retention::{OperationKind, Retention, RetentionPolicy, RetentionRequest, Selector};
use mneme_store::{
    CommitCommand, FaultAt, FaultPoint, FixedClock, NoFaults, Workspace, WorkspaceConfig, blob,
};
use tempfile::TempDir;

fn scope() -> ScopeId {
    ScopeId::new(ScopeClass::Project, "cedar").expect("scope")
}

fn rev(byte: u8) -> RevisionId {
    RevisionId::from_bytes([byte; 16])
}

struct Harness {
    _temp: TempDir,
    root: PathBuf,
    document: RecordId,
}

impl Harness {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().to_path_buf();
        let mut workspace = Workspace::create(
            &root,
            WorkspaceConfig {
                clock: Box::new(FixedClock::new(Timestamp::from_nanos(1_000))),
                faults: Box::new(NoFaults),
            },
        )
        .expect("workspace");
        let base = workspace.current_revision().expect("base");
        workspace
            .commit(CommitCommand {
                base,
                actor: "ui-test".to_owned(),
                scope: scope(),
                idempotency_key: "entity".to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::fixtures::entity_id(),
                    revision_id: rev(0x0b),
                    predecessor: None,
                    scope: scope(),
                    payload: {
                        let mut payload = mneme_core::fixtures::entity().payload;
                        payload.insert(
                            mneme_core::Symbol::from("properties"),
                            Value::symbol_dictionary([(
                                mneme_core::Symbol::from("nested"),
                                Value::sequence(vec![Value::integer(1)]),
                            )]),
                        );
                        payload
                    },
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("entity");
        let source = format!(
            "= Cedar Notes\n:entity-id: {}\n\nExact source bytes.\n",
            mneme_core::fixtures::entity_id().to_hex()
        );
        blob::publish_working_file(&root, "docs/notes.adoc", source.as_bytes())
            .expect("working file");
        let base = workspace.current_revision().expect("base");
        let mut documents = Documents::new(&mut workspace);
        let imported = documents
            .import_working_file(ImportRequest {
                actor: "ui-test".to_owned(),
                scope: scope(),
                base_revision: base,
                idempotency_key: "document".to_owned(),
                document_id: None,
                path: "docs/notes.adoc".to_owned(),
                title: Some("Cedar Notes".to_owned()),
                policy: DocumentPolicy::default(),
                render_config: RenderConfig::default(),
            })
            .expect("document");
        Harness {
            _temp: temp,
            root,
            document: imported.document_id,
        }
    }

    fn open(&self) -> WorkspaceController {
        WorkspaceController::open(&self.root, "ui-test", scope(), self.document).expect("open")
    }

    fn open_with_faults(&self, fault: FaultPoint) -> WorkspaceController {
        WorkspaceController::open_with_config(
            &self.root,
            "ui-test",
            scope(),
            self.document,
            WorkspaceConfig {
                clock: Box::new(FixedClock::new(Timestamp::from_nanos(2_000))),
                faults: Box::new(FaultAt(fault)),
            },
        )
        .expect("open")
    }
}

#[test]
fn draft_survives_restart_without_becoming_committed_source() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let committed = controller.state().source.clone();
    controller
        .set_draft("= Draft\n\nUnsaved draft.")
        .expect("draft");
    drop(controller);

    let reopened = harness.open();
    let draft = reopened.state().draft.as_ref().expect("draft restored");
    assert_eq!(draft.source, "= Draft\n\nUnsaved draft.");
    assert_eq!(reopened.state().source, committed);
    assert_ne!(reopened.state().source, draft.source);
    assert_eq!(
        DraftStore::new(&harness.root)
            .load(harness.document)
            .expect("load")
            .map(|d| d.source),
        Some("= Draft\n\nUnsaved draft.".to_owned())
    );
}

#[test]
fn save_is_idempotent_for_the_same_draft_intent_and_conflicts_on_external_edit() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let changed = format!(
        "= Cedar Notes\n:entity-id: {}\n\nChanged body.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    controller.set_draft(&changed).expect("draft");
    let draft = controller.state().draft.clone().expect("draft");
    // Simulate a lost response: a first commit happened but the UI still holds the draft.
    let mut workspace =
        Workspace::open(&harness.root, WorkspaceConfig::default()).expect("workspace");
    blob::publish_working_file(&harness.root, &draft.path, draft.source.as_bytes()).expect("write");
    let committed = Documents::new(&mut workspace)
        .import_working_file(ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: draft.base_revision,
            idempotency_key: draft.idempotency_key.clone(),
            document_id: Some(harness.document),
            path: draft.path.clone(),
            title: draft.title.clone(),
            policy: DocumentPolicy::default(),
            render_config: RenderConfig::default(),
        })
        .expect("first commit");
    let first_revision = committed.workspace_revision;
    let outcome = controller.save_draft().expect("retry");
    assert_eq!(outcome.revision, first_revision);
    assert_eq!(controller.state().source, changed);

    controller
        .set_draft("= Cedar Notes\n\nSecond body.\n")
        .expect("draft");
    blob::publish_working_file(&harness.root, "docs/notes.adoc", b"external edit")
        .expect("external");
    assert!(controller.save_draft().is_err());
    assert!(controller.state().draft.is_some());
}

#[test]
fn accepted_revision_survives_post_commit_fault() {
    let harness = Harness::new();
    let mut controller = harness.open_with_faults(FaultPoint::AfterCommit);
    let changed = format!(
        "= Cedar Notes\n:entity-id: {}\n\nCommitted before publication failed.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    controller.set_draft(&changed).expect("draft");
    let outcome = controller
        .save_draft()
        .expect("accepted revision is recovered from its idempotency key");
    assert!(outcome.status.starts_with("committed"), "{outcome:?}");
    assert_eq!(controller.state().revision, outcome.revision);
    assert_eq!(controller.state().source, changed);
    assert!(controller.state().draft.is_none());

    let reopened = harness.open();
    assert_eq!(reopened.state().source, changed);
    assert!(reopened.state().draft.is_none());
}

#[test]
fn property_edit_preserves_source_and_revalidates_stale_selection() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let projection = controller.projection().expect("projection");
    let entity = projection
        .entities
        .iter()
        .find(|entity| entity.canonical == mneme_core::fixtures::entity_id())
        .expect("entity");
    let selection = Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    assert_ne!(
        selection.projection,
        ProjectionId(selection.canonical.to_hex())
    );
    let before = controller.state().source.clone();
    let outcome = controller
        .apply(UiIntent::EditProperty {
            selection: selection.clone(),
            name: "owner".to_owned(),
            value: Value::string("ui"),
        })
        .expect("property")
        .expect("outcome");
    assert!(outcome.revision != selection.revision);
    assert_eq!(controller.state().source, before);

    let stale = controller.apply(UiIntent::EditProperty {
        selection,
        name: "owner".to_owned(),
        value: Value::string("other"),
    });
    assert!(stale.is_err());
}

#[test]
fn unsupported_values_are_read_only_and_render_as_typed_data() {
    let harness = Harness::new();
    let controller = harness.open();
    let projection = controller.projection().expect("projection");
    let entity = &projection.entities[0];
    let control = entity
        .editable_properties
        .iter()
        .find(|control| control.name == "nested")
        .expect("properties control");
    assert!(!control.editable);
    assert!(control.reason.is_some());
    assert_eq!(property_text(&control.value), "[1]");

    let mut controller = controller;
    let selection = Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    assert!(
        controller
            .edit_property(&selection, "nested", Value::sequence(vec![]))
            .is_err()
    );
}

#[test]
fn external_working_edit_is_recoverable_and_does_not_replace_committed_source() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let committed = controller.state().source.clone();
    blob::publish_working_file(&harness.root, "docs/notes.adoc", b"external draft")
        .expect("external");
    controller
        .set_draft("= UI draft\n\nKeep me.\n")
        .expect("draft");
    assert!(controller.save_draft().is_err());
    assert_eq!(controller.state().source, committed);
    assert_eq!(
        controller.state().draft.as_ref().expect("draft").source,
        "= UI draft\n\nKeep me.\n"
    );
}

#[test]
fn invalid_draft_keeps_diagnostics_and_committed_state() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let committed = controller.state().source.clone();
    controller
        .set_draft("= Cedar Notes\n:entity-id!:\n")
        .expect("draft persists");
    assert!(!controller.state().diagnostics.is_empty());
    assert_eq!(controller.state().source, committed);
    assert!(controller.state().draft.is_some());
}

#[test]
fn binding_change_is_an_explicit_source_edit_not_a_property_edit() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let projection = controller.projection().expect("projection");
    let entity = &projection.entities[0];
    let selection = Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    let before = controller.state().source.clone();
    let outcome = controller
        .change_binding(&selection, None)
        .expect("binding");
    assert!(outcome.revision != selection.revision);
    assert_ne!(controller.state().source, before);
    assert!(!controller.state().source.contains("entity-id"));
    assert_eq!(controller.state().entity, None);
}

#[test]
fn generation_change_invalidates_a_live_projection_selection() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let projection = controller.projection().expect("projection");
    let entity = &projection.entities[0];
    let selection = Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    let mut workspace =
        Workspace::open(&harness.root, WorkspaceConfig::default()).expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
    assert!(
        controller
            .edit_property(&selection, "owner", Value::string("blocked"))
            .is_err()
    );
    assert!(controller.state().generation > selection.generation);
}

#[test]
fn opening_a_document_outside_the_view_scope_is_denied() {
    let harness = Harness::new();
    let other_scope = ScopeId::new(ScopeClass::Project, "other").expect("scope");
    let Err(error) =
        WorkspaceController::open(&harness.root, "ui-test", other_scope, harness.document)
    else {
        panic!("cross-scope document must not load");
    };
    assert!(matches!(error, UiError::Denied));
}

#[test]
fn erasure_invalidates_cached_preview_rows_and_snippets() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let before = controller.state().clone();
    assert!(
        before
            .cached_rows
            .iter()
            .any(|row| !row.editable_properties.is_empty())
    );
    assert!(
        before
            .cached_snippets
            .iter()
            .any(|snippet| snippet.contains("Exact source bytes."))
    );
    assert!(preview_label(&before).contains("Exact source bytes."));
    assert_eq!(
        before.schema_version,
        mneme_core::envelope::PRODUCTION_SCHEMA_VERSION
    );
    assert_eq!(before.rule_version, "none");
    assert_eq!(before.index_version, "direct-workspace");
    let metadata = controller.view_metadata().expect("view metadata");
    assert_eq!(metadata.revision, before.revision);
    assert_eq!(metadata.generation, before.generation);
    assert_eq!(metadata.scope, scope());

    let source = {
        let mut workspace =
            Workspace::open(&harness.root, WorkspaceConfig::default()).expect("workspace");
        Documents::new(&mut workspace)
            .document(harness.document)
            .expect("document")
            .source
            .source
    };
    let mut workspace =
        Workspace::open(&harness.root, WorkspaceConfig::default()).expect("workspace");
    let base = workspace.current_revision().expect("base");
    Retention::new(&mut workspace)
        .execute(RetentionRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "ui-forget-source".to_owned(),
            operation: OperationKind::Forget,
            selector: Selector::Source(source),
            effective: None,
            policy: RetentionPolicy::default(),
        })
        .expect("forget source");

    controller
        .refresh()
        .expect_err("suppressed view is unavailable");
    let after = controller.state();
    assert!(after.unavailable.is_some());
    assert!(after.source.is_empty());
    assert!(after.cached_rows.is_empty());
    assert!(after.cached_snippets.is_empty());
    assert!(after.generation > before.generation);
    let preview = preview_label(after);
    assert!(preview.contains("UNAVAILABLE"));
    assert!(!preview.contains("Exact source bytes."));
    assert_eq!(controller.draft_source(), "");
    assert!(matches!(
        controller.set_draft("must not become visible"),
        Err(UiError::Denied)
    ));
}
