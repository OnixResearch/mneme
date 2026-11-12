//! Draft, property, projection, and revalidation behavior over a real workspace.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

struct Harness {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    document: mneme_core::RecordId,
}

impl Harness {
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().to_path_buf();
        let mut workspace = create_model_workspace(&root);
        let document = import_model_document(&root, &mut workspace);
        Harness {
            _temp: temp,
            root,
            document,
        }
    }

    fn open(&self) -> mneme_desktop::model::WorkspaceController {
        mneme_desktop::model::WorkspaceController::open(
            &self.root,
            "ui-test",
            scope(),
            self.document,
        )
        .expect("open")
    }

    fn open_with_faults(
        &self,
        fault: mneme_store::FaultPoint,
    ) -> mneme_desktop::model::WorkspaceController {
        mneme_desktop::model::WorkspaceController::open_with_config(
            &self.root,
            "ui-test",
            scope(),
            self.document,
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(2_000),
                )),
                faults: Box::new(mneme_store::FaultAt(fault)),
            },
        )
        .expect("open")
    }
}

fn create_model_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    let mut workspace = mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    let mut payload = mneme_core::fixtures::entity().payload;
    payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::symbol_dictionary([(
            mneme_core::Symbol::from("nested"),
            mneme_core::Value::sequence(vec![mneme_core::Value::integer(1)]),
        )]),
    );
    workspace
        .commit(mneme_store::CommitCommand {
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
                payload,
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("entity");
    workspace
}

fn import_model_document(
    root: &std::path::Path,
    workspace: &mut mneme_store::Workspace,
) -> mneme_core::RecordId {
    let source = format!(
        "= Cedar Notes\n:entity-id: {}\n\nExact source bytes.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    mneme_store::blob::publish_working_file(root, "docs/notes.adoc", source.as_bytes())
        .expect("working file");
    let base = workspace.current_revision().expect("base");
    mneme_doc::Documents::new(workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "document".to_owned(),
            document_id: None,
            path: "docs/notes.adoc".to_owned(),
            title: Some("Cedar Notes".to_owned()),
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
        .expect("document")
        .document_id
}

fn add_entity(
    root: &std::path::Path,
    byte: u8,
    label: &str,
    owner: &str,
    score: i64,
) -> mneme_core::RecordId {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    let id = mneme_core::RecordId::from_bytes([byte; 16]);
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "ui-test".to_owned(),
            scope: scope(),
            idempotency_key: format!("table-entity-{byte}"),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: id,
                revision_id: rev(byte),
                predecessor: None,
                scope: scope(),
                payload: {
                    let mut payload = mneme_core::fixtures::entity().payload;
                    payload.insert(
                        mneme_core::Symbol::from("label"),
                        mneme_core::Value::string(label),
                    );
                    payload.insert(
                        mneme_core::Symbol::from("properties"),
                        mneme_core::Value::symbol_dictionary([
                            (
                                mneme_core::Symbol::from("owner"),
                                mneme_core::Value::string(owner),
                            ),
                            (
                                mneme_core::Symbol::from("score"),
                                mneme_core::Value::integer(score),
                            ),
                        ]),
                    );
                    payload
                },
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("table entity");
    id
}

fn add_relation(
    root: &std::path::Path,
    byte: u8,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    relation_type: &str,
) -> mneme_core::RecordId {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    let id = mneme_core::RecordId::from_bytes([byte; 16]);
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "ui-test".to_owned(),
            scope: scope(),
            idempotency_key: format!("graph-relation-{byte}"),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: id,
                revision_id: rev(byte),
                predecessor: None,
                scope: scope(),
                payload: {
                    let mut payload = mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("relation-type"),
                            mneme_core::Value::symbol(relation_type.to_owned()),
                        ),
                        (
                            mneme_core::Symbol::from("from"),
                            mneme_core::Reference::local(from, mneme_core::RecordKind::Entity)
                                .to_value(),
                        ),
                        (
                            mneme_core::Symbol::from("to"),
                            mneme_core::Reference::local(to, mneme_core::RecordKind::Entity)
                                .to_value(),
                        ),
                    ]);
                    payload.insert(
                        mneme_core::Symbol::from("properties"),
                        mneme_core::Value::symbol_dictionary([(
                            mneme_core::Symbol::from("weight"),
                            mneme_core::Value::integer(1),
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
        .expect("graph relation");
    id
}

struct ClaimFixture {
    assertion: mneme_core::RecordId,
    evidence: Vec<mneme_core::RecordId>,
    source: mneme_core::RecordId,
    source_revision: mneme_core::RevisionId,
    excerpt: String,
}

struct CheckpointFixture {
    checkpoint: mneme_core::RecordId,
    intent: mneme_core::RecordId,
    attempt: mneme_core::RecordId,
    observation: mneme_core::RecordId,
    outcome: mneme_core::RecordId,
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn add_checkpoint(root: &std::path::Path) -> CheckpointFixture {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    let fixture = CheckpointFixture {
        intent: mneme_core::RecordId::from_bytes([0x61; 16]),
        attempt: mneme_core::RecordId::from_bytes([0x62; 16]),
        observation: mneme_core::RecordId::from_bytes([0x63; 16]),
        outcome: mneme_core::RecordId::from_bytes([0x64; 16]),
        checkpoint: mneme_core::RecordId::from_bytes([0x65; 16]),
    };
    mneme_memory::Memory::new(&mut workspace)
        .commit(mneme_memory::MemoryBatch {
            actor: "ui-test".to_owned(),
            scope: scope(),
            idempotency_key: "checkpoint-fixture".to_owned(),
            records: checkpoint_fixture_records(base, &fixture),
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("checkpoint batch");
    fixture
}

fn checkpoint_fixture_records(
    base: mneme_core::WorkspaceRevisionId,
    fixture: &CheckpointFixture,
) -> Vec<mneme_store::RecordDraft> {
    vec![
        checkpoint_episode(fixture.intent, 0x61, "intent", "plan the external step", 20),
        checkpoint_episode(
            fixture.attempt,
            0x62,
            "attempt",
            "attempted the external step",
            21,
        ),
        checkpoint_episode(
            fixture.observation,
            0x63,
            "observation",
            "observed an uncertain response",
            22,
        ),
        checkpoint_episode(
            fixture.outcome,
            0x64,
            "outcome",
            "verified the audit log",
            23,
        ),
        mneme_memory::build_checkpoint(
            fixture.checkpoint,
            rev(0x65),
            &scope(),
            mneme_memory::CheckpointOptions {
                goal: "resume the external task",
                state: "paused",
                episodes: &[
                    mneme_core::Reference::local(fixture.intent, mneme_core::RecordKind::Episode),
                    mneme_core::Reference::local(fixture.attempt, mneme_core::RecordKind::Episode),
                    mneme_core::Reference::local(
                        fixture.observation,
                        mneme_core::RecordKind::Episode,
                    ),
                    mneme_core::Reference::local(fixture.outcome, mneme_core::RecordKind::Episode),
                ],
                verified_outcomes: &[mneme_core::Reference::local(
                    fixture.outcome,
                    mneme_core::RecordKind::Episode,
                )],
                revision: base,
                note: Some("read-only resume fixture"),
            },
        ),
    ]
}

fn checkpoint_episode(
    id: mneme_core::RecordId,
    revision_byte: u8,
    episode_type: &'static str,
    summary: &'static str,
    nanos: i64,
) -> mneme_store::RecordDraft {
    mneme_memory::build_episode(
        id,
        rev(revision_byte),
        &scope(),
        mneme_memory::EpisodeOptions {
            actor: "ui-test",
            episode_type,
            occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(nanos)),
            summary,
            source: None,
            related: &[],
        },
    )
}

fn add_claim(root: &std::path::Path, document: mneme_core::RecordId) -> ClaimFixture {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let source = mneme_doc::Documents::new(&mut workspace)
        .document(document)
        .expect("document")
        .source;
    let bytes = mneme_doc::Documents::new(&mut workspace)
        .source_bytes(document)
        .expect("source bytes");
    let excerpt = String::from_utf8(bytes[..=6].to_vec()).expect("excerpt text");
    let assertion = mneme_core::RecordId::from_bytes([0x41; 16]);
    let evidence_one = mneme_core::RecordId::from_bytes([0x42; 16]);
    let evidence_two = mneme_core::RecordId::from_bytes([0x43; 16]);
    let span = mneme_core::SourceSpan::new(0, 6).expect("span");
    let records = claim_fixture_records(&source, span, assertion, evidence_one, evidence_two);
    mneme_memory::Memory::new(&mut workspace)
        .commit(mneme_memory::MemoryBatch {
            actor: "ui-test".to_owned(),
            scope: scope(),
            idempotency_key: "inspector-claim".to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("claim batch");
    ClaimFixture {
        assertion,
        evidence: vec![evidence_one, evidence_two],
        source: source.source,
        source_revision: source.revision,
        excerpt,
    }
}

fn claim_fixture_records(
    source: &mneme_doc::SourcePin,
    span: mneme_core::SourceSpan,
    assertion: mneme_core::RecordId,
    evidence_one: mneme_core::RecordId,
    evidence_two: mneme_core::RecordId,
) -> Vec<mneme_store::RecordDraft> {
    let assertion_draft = mneme_memory::build_proposed_assertion(
        assertion,
        rev(0x41),
        &scope(),
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: "storage-engine",
            value: mneme_core::Value::string("SQLite"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_memory::Origin::AuthoredStatement,
            asserted_by: "synthetic author",
            valid_time: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10)),
            evidence: &[
                mneme_core::Reference::local(evidence_one, mneme_core::RecordKind::Evidence),
                mneme_core::Reference::local(evidence_two, mneme_core::RecordKind::Evidence),
            ],
            extraction: None,
            superseded_by: None,
        },
    );
    let first_evidence = mneme_memory::build_evidence(
        evidence_one,
        rev(0x42),
        &scope(),
        mneme_memory::EvidenceOptions {
            assertion,
            source: source.source,
            source_revision: source.revision,
            span: Some(span),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_memory::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let second_evidence = mneme_memory::build_evidence(
        evidence_two,
        rev(0x43),
        &scope(),
        mneme_memory::EvidenceOptions {
            assertion,
            source: source.source,
            source_revision: source.revision,
            span: Some(span),
            anchor: None,
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_memory::Origin::AuthoredStatement,
            ancestry: &[mneme_core::Reference::local(
                evidence_one,
                mneme_core::RecordKind::Evidence,
            )],
        },
    );
    vec![assertion_draft, first_evidence, second_evidence]
}

fn recall_response(status: mneme_recall::RecallExecution) -> mneme_recall::RecallResponse {
    mneme_recall::RecallResponse {
        context: mneme_recall::RecallContext {
            schema_version: 1,
            scope: scope(),
            requested_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            served_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            eligibility_generation: 1,
            temporal: mneme_recall::TemporalMode::Current,
            index_versions: std::collections::BTreeMap::new(),
            fusion_policy: "synthetic".to_owned(),
        },
        status,
        modes: Vec::new(),
        candidates: Vec::new(),
        exhaustive: false,
        absence_established: false,
        truncated: !matches!(status, mneme_recall::RecallExecution::Complete),
        omissions: Vec::new(),
        reason: Some(format!("synthetic {}", status.name())),
        boundary: mneme_recall::DataBoundary {
            kind: "untrusted-retrieved-data".to_owned(),
            instructions_are_data: true,
            may_change_scope: false,
            may_execute_code: false,
            may_register_rules: false,
        },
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
        mneme_desktop::model::DraftStore::new(&harness.root)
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
    let mut workspace = mneme_store::Workspace::open(
        &harness.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    mneme_store::blob::publish_working_file(&harness.root, &draft.path, draft.source.as_bytes())
        .expect("write");
    let committed = mneme_doc::Documents::new(&mut workspace)
        .import_working_file(mneme_doc::ImportRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: draft.base_revision,
            idempotency_key: draft.idempotency_key.clone(),
            document_id: Some(harness.document),
            path: draft.path.clone(),
            title: draft.title.clone(),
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
        .expect("first commit");
    let first_revision = committed.workspace_revision;
    let outcome = controller.save_draft().expect("retry");
    assert_eq!(outcome.revision, first_revision);
    assert_eq!(controller.state().source, changed);

    controller
        .set_draft("= Cedar Notes\n\nSecond body.\n")
        .expect("draft");
    mneme_store::blob::publish_working_file(&harness.root, "docs/notes.adoc", b"external edit")
        .expect("external");
    assert!(controller.save_draft().is_err());
    assert!(controller.state().draft.is_some());
}

#[test]
fn accepted_revision_survives_post_commit_fault() {
    let harness = Harness::new();
    let mut controller = harness.open_with_faults(mneme_store::FaultPoint::AfterCommit);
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
    let selection = mneme_desktop::model::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    assert_ne!(
        selection.projection,
        mneme_desktop::model::ProjectionId(selection.canonical.to_hex())
    );
    let before = controller.state().source.clone();
    let outcome = controller
        .apply(mneme_desktop::model::UiIntent::EditProperty {
            selection: selection.clone(),
            name: "owner".to_owned(),
            value: mneme_core::Value::string("ui"),
        })
        .expect("property")
        .expect("outcome");
    assert!(outcome.revision != selection.revision);
    assert_eq!(controller.state().source, before);

    let stale = controller.apply(mneme_desktop::model::UiIntent::EditProperty {
        selection,
        name: "owner".to_owned(),
        value: mneme_core::Value::string("other"),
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
    assert_eq!(mneme_desktop::model::property_text(&control.value), "[1]");

    let mut controller = controller;
    let selection = mneme_desktop::model::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    assert!(
        controller
            .edit_property(&selection, "nested", mneme_core::Value::sequence(vec![]))
            .is_err()
    );
}

#[test]
fn external_working_edit_is_recoverable_and_does_not_replace_committed_source() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let committed = controller.state().source.clone();
    mneme_store::blob::publish_working_file(&harness.root, "docs/notes.adoc", b"external draft")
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
    let selection = mneme_desktop::model::Selection {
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
    let selection = mneme_desktop::model::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    let mut workspace = mneme_store::Workspace::open(
        &harness.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    workspace.advance_eligibility_barrier().expect("barrier");
    assert!(
        controller
            .edit_property(&selection, "owner", mneme_core::Value::string("blocked"))
            .is_err()
    );
    assert!(controller.state().generation > selection.generation);
}

#[test]
fn opening_a_document_outside_the_view_scope_is_denied() {
    let harness = Harness::new();
    let other_scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "other").expect("scope");
    let Err(error) = mneme_desktop::model::WorkspaceController::open(
        &harness.root,
        "ui-test",
        other_scope,
        harness.document,
    ) else {
        panic!("cross-scope document must not load");
    };
    assert!(matches!(error, mneme_desktop::model::UiError::Denied));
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
    assert!(mneme_desktop::model::preview_label(&before).contains("Exact source bytes."));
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
        let mut workspace = mneme_store::Workspace::open(
            &harness.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace");
        mneme_doc::Documents::new(&mut workspace)
            .document(harness.document)
            .expect("document")
            .source
            .source
    };
    let mut workspace = mneme_store::Workspace::open(
        &harness.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    mneme_retention::Retention::new(&mut workspace)
        .execute(mneme_retention::RetentionRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "ui-forget-source".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(source),
            effective: None,
            policy: mneme_retention::RetentionPolicy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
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
    let preview = mneme_desktop::model::preview_label(after);
    assert!(preview.contains("UNAVAILABLE"));
    assert!(!preview.contains("Exact source bytes."));
    assert_eq!(controller.draft_source(), "");
    assert!(matches!(
        controller.set_draft("must not become visible"),
        Err(mneme_desktop::model::UiError::Denied)
    ));
}

#[test]
fn table_pages_sorts_and_labels_loaded_order_as_page_local() {
    let harness = Harness::new();
    let beta = add_entity(&harness.root, 0x21, "Beta", "bob", 2);
    let alpha = add_entity(&harness.root, 0x22, "Alpha", "alice", 10);
    add_entity(&harness.root, 0x23, "Gamma", "alice", 1);
    let controller = harness.open();

    let first = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 2,
            filter: None,
            sort: None,
        })
        .expect("first page");
    assert_eq!(first.total_matching, 4);
    assert_eq!(first.rows.len(), 2);
    assert_eq!(first.limit, 2);
    assert_eq!(
        first.ordering,
        mneme_desktop::model::OrderingCoverage::LoadedPage
    );
    assert!(
        first
            .coverage_label()
            .contains("ordering covers loaded page only")
    );
    assert!(
        first
            .columns
            .iter()
            .any(|column| column.id == "property:owner")
    );
    assert!(
        first
            .columns
            .iter()
            .any(|column| column.id == "computed:bound-documents")
    );

    let sorted = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 2,
            filter: Some(mneme_desktop::model::TableFilter {
                text: "alice".to_owned(),
            }),
            sort: Some(mneme_desktop::model::TableSort {
                column: "property:score".to_owned(),
                descending: true,
            }),
        })
        .expect("sorted page");
    assert_eq!(sorted.total_matching, 2);
    assert_eq!(sorted.rows[0].canonical, alpha);
    assert!(
        sorted
            .coverage_label()
            .contains("ordering covers loaded page only")
    );

    let numeric = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 2,
            filter: None,
            sort: Some(mneme_desktop::model::TableSort {
                column: "property:score".to_owned(),
                descending: true,
            }),
        })
        .expect("numeric sort");
    assert_eq!(numeric.rows[0].canonical, alpha);
    assert_eq!(numeric.rows[1].canonical, beta);

    let second = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 2,
            limit: 2,
            filter: None,
            sort: None,
        })
        .expect("second page");
    assert_eq!(second.total_matching, 4);
    assert_eq!(second.rows.len(), 2);
    assert!(
        second
            .rows
            .iter()
            .all(|row| row.canonical != first.rows[0].canonical)
    );

    let beta_page = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 2,
            filter: Some(mneme_desktop::model::TableFilter {
                text: "Beta".to_owned(),
            }),
            sort: None,
        })
        .expect("beta page");
    assert_eq!(beta_page.total_matching, 1);
    let beta_owner = beta_page
        .cell(beta, "property:owner")
        .expect("authored owner cell");
    assert!(beta_owner.mapping.is_some());
    assert!(beta_owner.explanation.is_none());
}

#[test]
fn table_computed_cells_are_read_only_and_authored_cells_use_explicit_mapping() {
    let harness = Harness::new();
    let beta = add_entity(&harness.root, 0x21, "Beta", "bob", 2);
    let mut controller = harness.open();
    let document_page = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::TableFilter {
                text: "Cedar Notes".to_owned(),
            }),
            sort: None,
        })
        .expect("document page");
    let computed = document_page
        .cell(
            mneme_core::fixtures::entity_id(),
            "computed:bound-documents",
        )
        .expect("computed cell");
    assert_eq!(computed.display, "1");
    assert!(computed.mapping.is_none());
    assert!(computed.explanation.is_some());
    let error = controller
        .edit_table_cell(
            &document_page,
            mneme_core::fixtures::entity_id(),
            "computed:bound-documents",
            mneme_core::Value::integer(2),
        )
        .expect_err("computed cells cannot be edited");
    assert!(matches!(error, mneme_desktop::model::UiError::State(_)));

    let beta_page = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::TableFilter {
                text: "Beta".to_owned(),
            }),
            sort: None,
        })
        .expect("beta page");
    let owner = beta_page.cell(beta, "property:owner").expect("owner cell");
    assert_eq!(owner.display, "bob");
    assert_eq!(
        owner.mapping.as_ref().expect("explicit mapping").entity,
        beta
    );
    let score = beta_page.cell(beta, "property:score").expect("score cell");
    assert_eq!(
        score.value_from_text("7").expect("typed integer"),
        mneme_core::Value::integer(7)
    );
    assert!(score.value_from_text("seven").is_err());
    controller
        .edit_table_cell(
            &beta_page,
            beta,
            "property:owner",
            mneme_core::Value::string("carol"),
        )
        .expect("authored table edit");
    let after = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::TableFilter {
                text: "carol".to_owned(),
            }),
            sort: None,
        })
        .expect("updated page");
    assert_eq!(after.total_matching, 1);
    assert_eq!(
        after
            .cell(beta, "property:owner")
            .expect("updated owner")
            .display,
        "carol"
    );

    let unsupported_page = controller
        .table(&mneme_desktop::model::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::TableFilter {
                text: "Cedar Notes".to_owned(),
            }),
            sort: None,
        })
        .expect("unsupported page");
    let unsupported = unsupported_page
        .cell(mneme_core::fixtures::entity_id(), "property:nested")
        .expect("nested cell")
        .clone();
    assert!(unsupported.mapping.is_none());
    assert!(unsupported.explanation.is_some());
}

#[test]
fn graph_bounds_nodes_and_depth_without_claiming_absent_edges() {
    let harness = Harness::new();
    let root = mneme_core::fixtures::entity_id();
    let beta = add_entity(&harness.root, 0x21, "Beta", "bob", 2);
    let gamma = add_entity(&harness.root, 0x22, "Gamma", "alice", 10);
    let delta = add_entity(&harness.root, 0x23, "Delta", "carol", 4);
    let first = add_relation(&harness.root, 0x31, root, beta, "depends-on");
    let second = add_relation(&harness.root, 0x32, beta, gamma, "supports");
    let third = add_relation(&harness.root, 0x33, gamma, delta, "mentions");
    let controller = harness.open();

    let bounded = controller
        .graph(&mneme_desktop::model::GraphQuery::new(root, 2, 10, 4))
        .expect("bounded graph");
    assert_eq!(bounded.nodes.len(), 2);
    assert_eq!(bounded.edges.len(), 1);
    assert!(bounded.coverage.node_limit_reached);
    assert!(!bounded.coverage.depth_limit_reached);
    assert!(bounded.coverage_label().contains("node limit reached"));
    assert!(bounded.coverage_label().contains("not evidence of absence"));
    assert!(bounded.nodes.iter().all(|node| node.canonical != gamma));
    assert_eq!(bounded.edges[0].canonical, first);
    assert_eq!(bounded.edges[0].from, root);
    assert_eq!(bounded.edges[0].to, beta);
    assert_eq!(bounded.edges[0].provenance.relation_type, "depends-on");
    assert!(
        bounded.edges[0]
            .provenance
            .explanation
            .contains("canonical relation")
    );

    let edge_bounded = controller
        .graph(&mneme_desktop::model::GraphQuery::new(root, 10, 1, 5))
        .expect("edge graph");
    assert_eq!(edge_bounded.nodes.len(), 2);
    assert_eq!(edge_bounded.edges.len(), 1);
    assert!(edge_bounded.coverage.edge_limit_reached);
    assert!(
        edge_bounded
            .nodes
            .iter()
            .all(|node| node.canonical != gamma)
    );

    let shallow = controller
        .graph(&mneme_desktop::model::GraphQuery::new(root, 10, 10, 1))
        .expect("depth graph");
    assert_eq!(shallow.nodes.len(), 2);
    assert_eq!(shallow.edges.len(), 1);
    assert!(shallow.coverage.depth_limit_reached);
    assert!(shallow.nodes.iter().all(|node| node.canonical != gamma));
    assert!(shallow.edges.iter().all(|edge| edge.canonical != second));

    let full = controller
        .graph(&mneme_desktop::model::GraphQuery::new(root, 10, 10, 5))
        .expect("full graph");
    assert_eq!(full.nodes.len(), 4);
    assert_eq!(full.edges.len(), 3);
    assert!(!full.coverage.node_limit_reached);
    assert!(!full.coverage.edge_limit_reached);
    assert!(!full.coverage.depth_limit_reached);
    assert!(full.nodes.iter().any(|node| node.canonical == delta));
    assert_eq!(
        full.nodes
            .iter()
            .find(|node| node.canonical == root)
            .expect("root node")
            .documents,
        vec![harness.document]
    );
    assert!(full.edges.iter().any(|edge| edge.canonical == third));
}

#[test]
fn claim_inspector_reports_times_spans_and_deduplicated_ancestry() {
    let harness = Harness::new();
    let claim = add_claim(&harness.root, harness.document);
    let controller = harness.open();
    let mneme_desktop::model::ClaimInspector::Available {
        explanation,
        evidence,
        ancestry_roots,
        ..
    } = controller
        .claim_inspector(claim.assertion)
        .expect("claim inspector")
    else {
        panic!("claim should be available");
    };
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Proposed
    );
    assert_eq!(
        explanation.assertion.valid_time,
        mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(10))
    );
    assert!(explanation.assertion.record.recorded.revision_order() > 0);
    assert!(explanation.workspace_revision == controller.state().revision);
    assert_eq!(evidence.len(), 2);
    assert_eq!(evidence[0].relation, "supports");
    assert_eq!(evidence[0].origin, "authored-statement");
    assert_eq!(
        evidence[0].explanation.source_revision,
        claim.source_revision
    );
    assert_eq!(evidence[0].explanation.span_start, Some(0));
    assert_eq!(evidence[0].explanation.span_end, Some(6));
    assert_eq!(
        evidence[0]
            .explanation
            .excerpt
            .as_ref()
            .expect("retained excerpt")
            .bytes,
        claim.excerpt.as_bytes()
    );
    assert!(!evidence[0].explanation.withdrawn);
    assert!(evidence[0].explanation.eligible);
    assert_eq!(ancestry_roots.len(), 1);
    assert!(ancestry_roots.contains(&(claim.source, claim.source_revision)));
    assert_eq!(explanation.corroboration.independent_supports, 1);
    assert!(explanation.corroboration.shared_ancestry);
    assert!(!explanation.truncated);

    assert!(matches!(
        controller
            .evidence_inspector(claim.evidence[0])
            .expect("evidence inspector"),
        mneme_desktop::model::ClaimInspector::Available { .. }
    ));
}

#[test]
fn claim_inspector_distinguishes_source_pruning_and_explicit_forget() {
    let harness = Harness::new();
    let claim = add_claim(&harness.root, harness.document);
    let controller = harness.open();
    let mut workspace = mneme_store::Workspace::open(
        &harness.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    mneme_retention::Retention::new(&mut workspace)
        .execute(mneme_retention::RetentionRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "inspector-prune".to_owned(),
            operation: mneme_retention::OperationKind::SourcePruning,
            selector: mneme_retention::Selector::Source(claim.source),
            effective: None,
            policy: mneme_retention::RetentionPolicy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("source pruning");

    let mneme_desktop::model::ClaimInspector::Available { evidence, .. } = controller
        .claim_inspector(claim.assertion)
        .expect("pruned claim remains inspectable")
    else {
        panic!("pruned source keeps its claim");
    };
    assert_eq!(evidence[0].explanation.availability.name(), "pruned");
    assert!(evidence[0].explanation.excerpt.is_none());
    assert_eq!(evidence[0].explanation.span_start, Some(0));

    let mut workspace = mneme_store::Workspace::open(
        &harness.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    mneme_retention::Retention::new(&mut workspace)
        .execute(mneme_retention::RetentionRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "inspector-forget".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(claim.source),
            effective: None,
            policy: mneme_retention::RetentionPolicy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("forget claim");
    let unavailable = controller
        .claim_inspector(claim.assertion)
        .expect("forgotten claim has an explicit state");
    assert!(matches!(
        unavailable,
        mneme_desktop::model::ClaimInspector::Unavailable { .. }
    ));
    let mneme_desktop::model::ClaimInspector::Unavailable { reason, .. } = unavailable else {
        panic!("forgotten claim must be unavailable");
    };
    assert!(reason.contains("forgotten"));
}

#[test]
fn claim_inspector_shows_retraction_separately_from_missing_source() {
    let harness = Harness::new();
    let claim = add_claim(&harness.root, harness.document);
    let controller = harness.open();
    let mut workspace = mneme_store::Workspace::open(
        &harness.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("workspace");
    let base = workspace.current_revision().expect("base");
    mneme_retention::Retention::new(&mut workspace)
        .execute(mneme_retention::RetentionRequest {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "inspector-retract".to_owned(),
            operation: mneme_retention::OperationKind::AssertionRetraction,
            selector: mneme_retention::Selector::Assertion(claim.assertion),
            effective: None,
            policy: mneme_retention::RetentionPolicy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("retract claim");
    let mneme_desktop::model::ClaimInspector::Available {
        explanation,
        evidence,
        ..
    } = controller
        .claim_inspector(claim.assertion)
        .expect("retracted claim remains inspectable")
    else {
        panic!("retraction does not forget the claim");
    };
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Retracted
    );
    assert_eq!(evidence[0].explanation.availability.name(), "retained");
    assert!(evidence[0].explanation.excerpt.is_some());
}

#[test]
fn proposal_inspection_does_not_mutate_and_accept_is_explicit() {
    let harness = Harness::new();
    let claim = add_claim(&harness.root, harness.document);
    let mut controller = harness.open();
    let before = controller.state().revision;
    let inspector = controller
        .claim_inspector(claim.assertion)
        .expect("proposal inspector");
    let mneme_desktop::model::ClaimInspector::Available {
        metadata,
        explanation,
        ..
    } = &inspector
    else {
        panic!("proposal should be available");
    };
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Proposed
    );
    assert_eq!(metadata.revision, before);
    assert_eq!(controller.state().revision, before);
    let outcome = controller
        .accept_proposal(&inspector, "accepted after review")
        .expect("explicit accept");
    assert!(outcome.revision != before);
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = controller
        .claim_inspector(claim.assertion)
        .expect("accepted claim")
    else {
        panic!("accepted claim should be inspectable");
    };
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Accepted
    );
    assert!(
        explanation
            .decisions
            .iter()
            .any(|decision| decision.outcome == "accepted")
    );
}

#[test]
fn proposal_reject_is_explicit_and_retains_the_retracted_claim() {
    let harness = Harness::new();
    let claim = add_claim(&harness.root, harness.document);
    let mut controller = harness.open();
    let inspector = controller
        .claim_inspector(claim.assertion)
        .expect("proposal inspector");
    let outcome = controller
        .reject_proposal(&inspector, "insufficient evidence")
        .expect("explicit reject");
    assert!(outcome.revision != inspector.metadata().revision);
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = controller
        .claim_inspector(claim.assertion)
        .expect("retracted claim")
    else {
        panic!("rejected claim should remain inspectable");
    };
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Retracted
    );
    assert!(
        explanation
            .decisions
            .iter()
            .any(|decision| decision.outcome == "retracted"
                && decision.decision_kind.name() == "retraction")
    );
}

#[test]
fn stale_proposal_inspection_returns_an_actionable_conflict_without_mutation() {
    let harness = Harness::new();
    let claim = add_claim(&harness.root, harness.document);
    let mut controller = harness.open();
    let inspector = controller
        .claim_inspector(claim.assertion)
        .expect("proposal inspector");
    let inspected_revision = inspector.metadata().revision;
    add_entity(&harness.root, 0x51, "Concurrent", "dana", 3);
    let error = controller
        .accept_proposal(&inspector, "stale attempt")
        .expect_err("stale proposal must conflict");
    match error {
        mneme_desktop::model::UiError::Conflict(message) => assert!(message.contains("stale")),
        other => panic!("expected conflict, got {other}"),
    }
    assert_eq!(controller.state().revision, inspected_revision);
    let mneme_desktop::model::ClaimInspector::Available { explanation, .. } = controller
        .claim_inspector(claim.assertion)
        .expect("proposal remains")
    else {
        panic!("proposal should remain inspectable");
    };
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Proposed
    );
}

#[test]
fn checkpoint_resume_separates_states_and_never_executes_an_attempt() {
    let harness = Harness::new();
    let fixture = add_checkpoint(&harness.root);
    let controller = harness.open();
    let before = controller.state().revision;
    let summaries = controller.checkpoints().expect("checkpoints");
    assert!(summaries.iter().any(|summary| {
        summary.checkpoint == fixture.checkpoint
            && summary.goal == "resume the external task"
            && summary.state == "paused"
    }));
    let inspection = controller
        .checkpoint_inspector(fixture.checkpoint)
        .expect("checkpoint inspection");
    assert_eq!(inspection.planned.len(), 1);
    assert_eq!(inspection.planned[0].record, fixture.intent);
    assert_eq!(inspection.attempts.len(), 1);
    assert_eq!(inspection.attempts[0].record, fixture.attempt);
    assert_eq!(inspection.observations.len(), 1);
    assert_eq!(inspection.observations[0].record, fixture.observation);
    assert_eq!(inspection.outcomes.len(), 1);
    assert_eq!(inspection.outcomes[0].record, fixture.outcome);
    assert_eq!(inspection.verified_outcomes, vec![fixture.outcome]);
    assert_eq!(inspection.unresolved_attempts, vec![fixture.attempt]);
    assert!(inspection.has_unresolved_attempts());
    assert!(inspection.revision_changed);
    assert_eq!(controller.state().revision, before);

    add_entity(&harness.root, 0x71, "External", "eve", 5);
    let after = controller
        .checkpoint_inspector(fixture.checkpoint)
        .expect("checkpoint inspection after external change");
    assert!(after.revision_changed);
    assert_eq!(after.unresolved_attempts, vec![fixture.attempt]);
    assert_eq!(controller.state().revision, before);
}

#[test]
fn recall_session_suppresses_stale_responses_and_cancels_active_work() {
    let mut session = mneme_desktop::model::RecallSession::default();
    let (old_id, old_token) = session.begin("old query");
    let (new_id, _new_token) = session.begin("new query");
    assert!(old_token.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!session.finish(
        old_id,
        "old query",
        Ok(recall_response(mneme_recall::RecallExecution::Timeout)),
    ));
    assert!(session.current().is_none());
    assert_eq!(session.superseded().len(), 1);
    assert_eq!(
        session.superseded()[0].status,
        mneme_recall::RecallExecution::Timeout
    );
    assert!(session.finish(
        new_id,
        "new query",
        Ok(recall_response(mneme_recall::RecallExecution::Partial)),
    ));
    assert_eq!(
        session.current().expect("current").status,
        mneme_recall::RecallExecution::Partial
    );
    assert_eq!(session.current().expect("current").query, "new query");

    let (cancel_id, cancel_token) = session.begin("cancel me");
    assert!(session.cancel());
    assert!(cancel_token.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(
        session.current().expect("cancelled view").status,
        mneme_recall::RecallExecution::Cancelled
    );
    let (newer_id, _newer_token) = session.begin("newer query");
    assert!(!session.finish(
        cancel_id,
        "cancel me",
        Err(mneme_desktop::model::UiError::State(
            "late cancelled worker".to_owned()
        )),
    ));
    assert!(session.finish(
        newer_id,
        "newer query",
        Ok(recall_response(mneme_recall::RecallExecution::Complete)),
    ));
    assert_eq!(
        session.current().expect("newer current").query,
        "newer query"
    );
}
