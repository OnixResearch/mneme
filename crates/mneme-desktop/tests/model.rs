//! Draft, property, projection, and revalidation behavior over a real workspace.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by assertion, not a production path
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
    mneme_store::payload::publish_working_file(root, "docs/notes.adoc", source.as_bytes())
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
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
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
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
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

fn recall_response(status: mneme_recall::Execution) -> mneme_recall::Response {
    mneme_recall::Response {
        context: mneme_recall::Context {
            schema_version: 1,
            scope: scope(),
            requested_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            served_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            current_revision: mneme_core::WorkspaceRevisionId::from_bytes([1; 16]),
            stale: false,
            eligibility_generation: 1,
            temporal: mneme_recall::TemporalMode::Current,
            at: mneme_core::Timestamp::from_nanos(0),
            index_versions: std::collections::BTreeMap::new(),
            fusion_policy: "synthetic".to_owned(),
        },
        status,
        modes: Vec::new(),
        candidates: Vec::new(),
        exhaustive: false,
        absence_established: false,
        truncated: !matches!(status, mneme_recall::Execution::Complete),
        // The fixture never runs the engine: it returns no candidate and spends
        // nothing against the lexical request's limits.
        budget: mneme_recall::BudgetUse {
            items_used: 0,
            items_allowed: 8,
            text_bytes_used: 0,
            text_bytes_allowed: 4096,
            excerpt_bytes_used: 0,
            excerpt_bytes_allowed: 1024,
            elapsed_ms_used: 0,
            elapsed_ms_allowed: 500,
            work_used: 0,
            work_allowed: 20_000_000,
        },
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

fn forget_source(root: &std::path::Path, source: mneme_core::RecordId, key: &str) {
    let _ = forget_source_with_outcome(root, source, key);
}

fn forget_source_with_outcome(
    root: &std::path::Path,
    source: mneme_core::RecordId,
    key: &str,
) -> mneme_retention::Outcome {
    let mut workspace = test_workspace(root);
    let base = workspace.current_revision().expect("base");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: key.to_owned(),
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
        .expect("forget source")
}

fn selection_for(
    controller: &mneme_desktop::model::WorkspaceController,
    canonical: mneme_core::RecordId,
) -> mneme_desktop::model::views::entities::Selection {
    let projection = controller.projection().expect("projection");
    let entity = projection
        .entities
        .iter()
        .find(|entity| entity.canonical == canonical)
        .expect("entity");
    mneme_desktop::model::views::entities::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    }
}

struct AvailableClaim {
    metadata: mneme_desktop::model::views::ViewMetadata,
    explanation: Box<mneme_memory::Explanation>,
    evidence: Vec<mneme_desktop::model::views::audit::ClaimEvidence>,
    ancestry_roots: Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
}

fn available_claim(
    inspector: mneme_desktop::model::views::audit::ClaimInspector,
) -> Option<AvailableClaim> {
    match inspector {
        mneme_desktop::model::views::audit::ClaimInspector::Available {
            metadata,
            explanation,
            evidence,
            ancestry_roots,
        } => Some(AvailableClaim {
            metadata,
            explanation,
            evidence,
            ancestry_roots,
        }),
        mneme_desktop::model::views::audit::ClaimInspector::Unavailable { .. } => None,
    }
}

fn unavailable_reason(
    inspector: mneme_desktop::model::views::audit::ClaimInspector,
) -> Option<String> {
    match inspector {
        mneme_desktop::model::views::audit::ClaimInspector::Available { .. } => None,
        mneme_desktop::model::views::audit::ClaimInspector::Unavailable { reason, .. } => {
            Some(reason)
        }
    }
}

fn conflict_message(error: mneme_desktop::model::UiError) -> Option<String> {
    if let mneme_desktop::model::UiError::Conflict(message) = error {
        Some(message)
    } else {
        None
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
        mneme_desktop::model::views::persistence::DraftStore::new(&harness.root)
            .load(harness.document)
            .expect("load")
            .map(|d| d.source),
        Some("= Draft\n\nUnsaved draft.".to_owned())
    );
}

#[test]
fn discarding_one_controller_does_not_delete_another_controllers_draft() {
    let harness = Harness::new();
    let mut first = harness.open();
    let mut second = harness.open();
    first
        .set_draft("= Cedar Notes\n\nfirst window text\n")
        .expect("first draft");
    second
        .set_draft("= Cedar Notes\n\nsecond window text\n")
        .expect("second draft");

    first.discard_draft().expect("discard first window draft");

    assert_eq!(
        mneme_desktop::model::views::persistence::DraftStore::new(&harness.root)
            .load(harness.document)
            .expect("read remaining draft")
            .map(|draft| draft.source),
        Some("= Cedar Notes\n\nsecond window text\n".to_owned()),
        "discarding one session must preserve the other session's durable text"
    );
}

#[test]
fn independent_drafts_are_discoverable_and_recoverable_by_explicit_choice() {
    let harness = Harness::new();
    let mut first = harness.open();
    let mut second = harness.open();
    let first_text = "= Cedar Notes\n\nfirst independent draft\n";
    let second_text = "= Cedar Notes\n\nsecond independent draft\n";
    first.set_draft(first_text).expect("first draft");
    second.set_draft(second_text).expect("second draft");
    drop(first);
    drop(second);

    let mut reopened = harness.open();
    assert!(reopened.state().draft.is_none());
    let inventory = reopened.available_drafts().expect("enumerate sessions");
    assert!(inventory.complete, "{inventory:?}");
    assert_eq!(
        inventory.candidates.len(),
        2,
        "both sessions must remain distinct"
    );
    assert_ne!(
        inventory.candidates[0].session_id,
        inventory.candidates[1].session_id
    );
    let selected = inventory
        .candidates
        .iter()
        .find(|candidate| candidate.draft.source == first_text)
        .expect("first draft candidate");
    reopened
        .recover_draft(selected)
        .expect("recover chosen session");
    assert_eq!(reopened.draft_source(), first_text);
    let other = inventory
        .candidates
        .iter()
        .find(|candidate| candidate.draft.source == second_text)
        .expect("second draft candidate");
    assert!(reopened.recover_draft(other).is_err());
    assert_eq!(
        reopened.draft_source(),
        first_text,
        "a second recovery cannot replace current text"
    );
    reopened.discard_draft().expect("discard recovered session");

    let remaining = reopened.available_drafts().expect("re-enumerate sessions");
    assert!(remaining.complete, "{remaining:?}");
    assert_eq!(remaining.candidates.len(), 1);
    assert_eq!(remaining.candidates[0].draft.source, second_text);
}

#[test]
fn legacy_migration_preserves_the_persisted_bytes() {
    let harness = Harness::new();
    let directory = harness.root.join(".mneme-ui/drafts");
    std::fs::create_dir_all(&directory).expect("draft directory");
    let legacy = directory.join(format!("{}.json", harness.document.to_hex()));
    let source = "= Cedar Notes\r\n\r\nlegacy bytes stay exact\r\n";
    let bytes = serde_json::json!({
        "document": harness.document.to_hex(),
        "path": "docs/notes.adoc",
        "title": "Cedar Notes",
        "base_revision": test_workspace(&harness.root)
            .current_revision()
            .expect("current revision")
            .to_hex(),
        "source": source,
        "idempotency_key": "legacy-draft",
    })
    .to_string()
    .into_bytes();
    std::fs::write(&legacy, &bytes).expect("legacy draft");

    let controller = harness.open();
    assert_eq!(controller.draft_source(), source);
    let inventory = controller.available_drafts().expect("migrated inventory");
    assert!(inventory.complete, "{inventory:?}");
    assert_eq!(inventory.candidates.len(), 1);
    assert!(inventory.candidates[0].session_id.is_some());
    assert_eq!(
        std::fs::read(inventory.candidates[0].path()).expect("migrated bytes"),
        bytes,
        "migration must carry the original serialized bytes without rewriting them"
    );
    assert!(
        !legacy.exists(),
        "the migrated legacy path is no longer authoritative"
    );
}

#[test]
fn an_older_save_completion_does_not_remove_a_newer_persisted_edit() {
    let harness = Harness::new();
    let mut editor = harness.open();
    let older = "= Cedar Notes\n\nolder saved text\n";
    let newer = "= Cedar Notes\n\nnewer unsaved text\n";
    editor.set_draft(older).expect("older draft");
    let mut background_save = editor.clone();
    editor.set_draft(newer).expect("newer draft");

    background_save.save_draft().expect("complete older save");

    assert_eq!(
        mneme_desktop::model::views::persistence::DraftStore::new(&harness.root)
            .load(harness.document)
            .expect("read newer draft")
            .map(|draft| draft.source),
        Some(newer.to_owned()),
        "completion may remove only the exact draft version captured by that save"
    );
}

#[test]
fn reading_a_post_flush_interrupted_draft_does_not_unlink_its_temporary() {
    use std::io::Write as _;

    let harness = Harness::new();
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\nwriter-owned session draft\n")
        .expect("persist draft");
    let document = controller.state().document;
    let candidate = controller
        .available_drafts()
        .expect("inventory")
        .candidates
        .into_iter()
        .find(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final
        })
        .expect("final candidate");
    let temporary =
        candidate.artifact_path(mneme_desktop::model::views::persistence::DraftArtifact::Temporary);
    let bytes = std::fs::read(candidate.path()).expect("persisted bytes");
    let mut interrupted_writer = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .expect("temporary draft");
    interrupted_writer
        .write_all(&bytes)
        .expect("write complete temporary bytes");
    interrupted_writer
        .sync_all()
        .expect("flush interrupted bytes");

    let inventory =
        mneme_desktop::model::views::persistence::DraftStore::new(&harness.root).discover(document);
    assert!(inventory.complete, "{inventory:?}");
    assert!(
        inventory.candidates.iter().any(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Temporary
                && candidate.path() == temporary
        }),
        "the flushed temporary remains discoverable while the writer owns its session"
    );

    assert!(
        temporary.exists(),
        "a reader must not unlink a writer-owned temporary"
    );
    assert_eq!(std::fs::read(&temporary).expect("inspect temporary"), bytes);
}

#[test]
fn save_is_idempotent_for_the_same_draft_intent_and_conflicts_on_external_edit() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let changed = format!(
        "= Cedar Notes\n:entity-id: {}\n\nChanged body.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    controller.set_draft(changed.as_str()).expect("draft");
    let draft = controller.state().draft.clone().expect("draft");
    // Simulate a lost response: a first commit happened but the UI still holds the draft.
    let mut workspace = test_workspace(&harness.root);
    let committed = mneme_doc::Documents::new(&mut workspace)
        .save_source(
            mneme_doc::ImportRequest {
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
            },
            draft.source.as_bytes(),
        )
        .expect("first commit");
    let first_revision = committed.workspace_revision;
    let outcome = controller.save_draft().expect("retry");
    assert_eq!(outcome.revision, first_revision);
    assert_eq!(controller.state().source, changed);

    controller
        .set_draft("= Cedar Notes\n\nSecond body.\n")
        .expect("draft");
    mneme_store::payload::publish_working_file(&harness.root, "docs/notes.adoc", b"external edit")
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
    controller.set_draft(changed.as_str()).expect("draft");
    let outcome = controller
        .save_draft()
        .expect("accepted revision is recovered from its idempotency key");
    // The fault is injected into the controller's own commit, so this test
    // exercises the lost-response branch instead of a fault-free first attempt.
    assert_eq!(controller.recovered_saves().len(), 1);
    assert!(
        controller.recovered_saves()[0].contains("fault injected at AfterCommit"),
        "{:?}",
        controller.recovered_saves()
    );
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
    let selection = mneme_desktop::model::views::entities::Selection {
        projection: entity.projection.clone(),
        canonical: entity.canonical,
        revision: projection.revision,
        generation: projection.generation,
    };
    assert_ne!(
        selection.projection,
        mneme_desktop::model::views::entities::ProjectionId(selection.canonical.to_hex())
    );
    let before = controller.state().source.clone();
    let outcome = controller
        .apply(
            mneme_desktop::model::views::runtime::UiIntent::EditProperty {
                selection: selection.clone(),
                name: "owner".to_owned(),
                value: mneme_core::Value::string("ui"),
            },
        )
        .expect("property")
        .expect("outcome");
    assert!(outcome.revision != selection.revision);
    assert_eq!(controller.state().source, before);

    let stale = controller.apply(
        mneme_desktop::model::views::runtime::UiIntent::EditProperty {
            selection,
            name: "owner".to_owned(),
            value: mneme_core::Value::string("other"),
        },
    );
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
    assert_eq!(
        mneme_desktop::model::views::runtime::property_text(&control.value),
        "[1]"
    );

    let mut controller = controller;
    let selection = mneme_desktop::model::views::entities::Selection {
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
    mneme_store::payload::publish_working_file(&harness.root, "docs/notes.adoc", b"external draft")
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
    let selection = mneme_desktop::model::views::entities::Selection {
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
    let selection = mneme_desktop::model::views::entities::Selection {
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
    let error = mneme_desktop::model::WorkspaceController::open(
        &harness.root,
        "ui-test",
        other_scope,
        harness.document,
    )
    .err()
    .expect("cross-scope document must not load");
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
    assert!(
        mneme_desktop::model::views::runtime::preview_label(&before)
            .contains("Exact source bytes.")
    );
    assert_eq!(
        before.schema_version,
        mneme_core::wire::PRODUCTION_SCHEMA_VERSION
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
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "ui-forget-source".to_owned(),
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

    controller
        .refresh()
        .expect_err("suppressed view is unavailable");
    let after = controller.state();
    assert!(after.unavailable.is_some());
    assert!(after.source.is_empty());
    assert!(after.cached_rows.is_empty());
    assert!(after.cached_snippets.is_empty());
    // A failed reload keeps the previous labels, so the poll retries instead of
    // treating the unavailable content as current.
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.generation, before.generation);
    let head = controller.view_metadata().expect("head");
    assert!(head.generation > before.generation);
    assert_ne!(
        (head.revision, head.generation),
        (after.revision, after.generation)
    );
    let preview = mneme_desktop::model::views::runtime::preview_label(after);
    assert!(preview.contains("UNAVAILABLE"));
    assert!(!preview.contains("Exact source bytes."));
    assert_eq!(controller.draft_source(), "");
    assert!(matches!(
        controller.set_draft("must not become visible"),
        Err(mneme_desktop::model::UiError::Denied)
    ));
}

#[test]
fn table_pages_sort_the_full_result_and_label_that_coverage() {
    let harness = Harness::new();
    let beta = add_entity(&harness.root, 0x21, "Beta", "bob", 2);
    let alpha = add_entity(&harness.root, 0x22, "Alpha", "alice", 10);
    add_entity(&harness.root, 0x23, "Gamma", "alice", 1);
    let controller = harness.open();

    let first = controller
        .table(&mneme_desktop::model::views::tables::TableQuery {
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
        mneme_desktop::model::views::tables::OrderingCoverage::FullResult
    );
    assert!(
        first
            .coverage_label()
            .contains("ordering covers the full query result")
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
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 2,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
                text: "alice".to_owned(),
            }),
            sort: Some(mneme_desktop::model::views::tables::TableSort {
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
            .contains("ordering covers the full query result")
    );

    let numeric = controller
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 2,
            filter: None,
            sort: Some(mneme_desktop::model::views::tables::TableSort {
                column: "property:score".to_owned(),
                descending: true,
            }),
        })
        .expect("numeric sort");
    assert_eq!(numeric.rows[0].canonical, alpha);
    assert_eq!(numeric.rows[1].canonical, beta);

    let second = controller
        .table(&mneme_desktop::model::views::tables::TableQuery {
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
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 2,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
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
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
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
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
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
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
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
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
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
        .graph(&mneme_desktop::model::views::relations::GraphQuery::new(
            root, 2, 10, 4,
        ))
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
        .graph(&mneme_desktop::model::views::relations::GraphQuery::new(
            root, 10, 1, 5,
        ))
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
        .graph(&mneme_desktop::model::views::relations::GraphQuery::new(
            root, 10, 10, 1,
        ))
        .expect("depth graph");
    assert_eq!(shallow.nodes.len(), 2);
    assert_eq!(shallow.edges.len(), 1);
    assert!(shallow.coverage.depth_limit_reached);
    assert!(shallow.nodes.iter().all(|node| node.canonical != gamma));
    assert!(shallow.edges.iter().all(|edge| edge.canonical != second));

    let full = controller
        .graph(&mneme_desktop::model::views::relations::GraphQuery::new(
            root, 10, 10, 5,
        ))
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
    let available = available_claim(
        controller
            .claim_inspector(claim.assertion)
            .expect("claim inspector"),
    )
    .expect("claim should be available");
    let explanation = available.explanation;
    let evidence = available.evidence;
    let ancestry_roots = available.ancestry_roots;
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
        mneme_desktop::model::views::audit::ClaimInspector::Available { .. }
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
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "inspector-prune".to_owned(),
            operation: mneme_retention::OperationKind::SourcePruning,
            selector: mneme_retention::Selector::Source(claim.source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("source pruning");

    let evidence = available_claim(
        controller
            .claim_inspector(claim.assertion)
            .expect("pruned claim remains inspectable"),
    )
    .expect("pruned source keeps its claim")
    .evidence;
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
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "inspector-forget".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(claim.source),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("forget claim");
    let reason = unavailable_reason(
        controller
            .claim_inspector(claim.assertion)
            .expect("forgotten claim has an explicit state"),
    )
    .expect("forgotten claim must be unavailable");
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
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: scope(),
            base_revision: base,
            idempotency_key: "inspector-retract".to_owned(),
            operation: mneme_retention::OperationKind::AssertionRetraction,
            selector: mneme_retention::Selector::Assertion(claim.assertion),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })
        .expect("retract claim");
    let available = available_claim(
        controller
            .claim_inspector(claim.assertion)
            .expect("retracted claim remains inspectable"),
    )
    .expect("retraction does not forget the claim");
    let explanation = available.explanation;
    let evidence = available.evidence;
    assert_eq!(
        explanation.assertion.lifecycle,
        mneme_core::Lifecycle::Retracted
    );
    assert_eq!(evidence[0].explanation.availability.name(), "retained");
    assert!(evidence[0].explanation.excerpt.is_some());
}

/// Commit one observation by `actor`.
fn add_observation(root: &std::path::Path, byte: u8, actor: &str, summary: &str) {
    let mut workspace = test_workspace(root);
    let episode = mneme_memory::build_episode(
        mneme_core::RecordId::from_bytes([byte; 16]),
        rev(byte),
        &scope(),
        mneme_memory::EpisodeOptions {
            actor,
            episode_type: "observation",
            occurred: mneme_core::ValidTime::since(mneme_core::Timestamp::from_nanos(5)),
            summary,
            source: None,
            related: &[],
        },
    );
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: actor.to_owned(),
            scope: scope(),
            idempotency_key: format!("observation-{byte}"),
            records: vec![episode],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("observation");
}

#[test]
fn the_inbox_lists_proposals_and_what_other_actors_recorded() {
    let harness = Harness::new();
    add_observation(&harness.root, 0x61, "ui-test", "the reader's own note");
    let claim = add_claim(&harness.root, harness.document);
    add_observation(&harness.root, 0x62, "agent-a", "the cache is cold");
    let vault = mneme_desktop::notes::Vault::open(&harness.root, "ui-test", scope());
    let inbox = vault.inbox().expect("inbox");
    assert_eq!(inbox.proposals.total, 1);
    let proposal = inbox.proposals.items.first().expect("proposal");
    assert_eq!(proposal.claim, claim.assertion);
    assert_eq!(
        mneme_notes::listing::inbox::claim_text(proposal),
        "Cedar Notes — storage-engine: \"SQLite\""
    );
    assert_eq!(
        (proposal.proposed_by.as_str(), proposal.evidence),
        ("synthetic author", 2)
    );
    let activity: Vec<String> = inbox
        .activity
        .items
        .iter()
        .map(mneme_notes::listing::inbox::sentence)
        .collect();
    assert_eq!(
        activity,
        vec![
            "agent-a recorded observation: the cache is cold".to_owned(),
            "synthetic author proposed Cedar Notes — storage-engine: \"SQLite\"".to_owned(),
        ],
        "newest first, and the reader's own records are left out"
    );
    let mut controller = harness.open();
    let inspector = controller
        .claim_inspector(claim.assertion)
        .expect("proposal inspector");
    controller
        .accept_proposal(&inspector, "checked")
        .expect("accept");
    let decided = vault.inbox().expect("inbox after the decision");
    assert_eq!(
        decided.proposals.total, 0,
        "an accepted proposal leaves the inbox"
    );
    assert_eq!(
        decided.activity.total, 1,
        "the reader's own decision is not activity, and a decided claim is reported by its decision"
    );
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
    let available = available_claim(inspector.clone()).expect("proposal should be available");
    let metadata = available.metadata;
    let explanation = available.explanation;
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
    let explanation = available_claim(
        controller
            .claim_inspector(claim.assertion)
            .expect("accepted claim"),
    )
    .expect("accepted claim should be inspectable")
    .explanation;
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
    let explanation = available_claim(
        controller
            .claim_inspector(claim.assertion)
            .expect("retracted claim"),
    )
    .expect("rejected claim should remain inspectable")
    .explanation;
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
    let message = conflict_message(error).expect("expected conflict, got a different error");
    assert!(message.contains("stale"));
    assert_eq!(controller.state().revision, inspected_revision);
    let explanation = available_claim(
        controller
            .claim_inspector(claim.assertion)
            .expect("proposal remains"),
    )
    .expect("proposal should remain inspectable")
    .explanation;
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
    let mut session = mneme_desktop::model::views::search::RecallSession::default();
    let (old_id, old_token) = session.begin("old query");
    let (new_id, _new_token) = session.begin("new query");
    assert!(old_token.load(std::sync::atomic::Ordering::Relaxed));
    assert!(!session.finish(
        old_id,
        "old query",
        Ok(recall_response(mneme_recall::Execution::Timeout)),
    ));
    assert!(session.current().is_none());
    assert_eq!(session.superseded().len(), 1);
    assert_eq!(
        session.superseded()[0].status,
        mneme_recall::Execution::Timeout
    );
    assert!(session.finish(
        new_id,
        "new query",
        Ok(recall_response(mneme_recall::Execution::Partial)),
    ));
    assert_eq!(
        session.current().expect("current").status,
        mneme_recall::Execution::Partial
    );
    assert_eq!(session.current().expect("current").query, "new query");

    let (cancel_id, cancel_token) = session.begin("cancel me");
    assert!(session.cancel());
    assert!(cancel_token.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(
        session.current().expect("cancelled view").status,
        mneme_recall::Execution::Cancelled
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
        Ok(recall_response(mneme_recall::Execution::Complete)),
    ));
    assert_eq!(
        session.current().expect("newer current").query,
        "newer query"
    );
}

#[test]
fn unrelated_commit_never_reopens_an_erased_note() {
    let harness = Harness::new();
    let beta = add_entity(&harness.root, 0x21, "Beta", "bob", 2);
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\nExact source bytes. edited\n")
        .expect("draft");
    let source = document_source(&harness.root, harness.document);
    forget_source(&harness.root, source, "ui-forget-reopen");
    controller
        .refresh()
        .expect_err("suppressed view is unavailable");
    assert!(controller.state().unavailable.is_some());
    assert_eq!(controller.draft_source(), "");
    assert!(
        controller
            .state()
            .diagnostics
            .iter()
            .chain(controller.state().cached_snippets.iter())
            .all(|line| !line.contains("edited")),
        "{:?}",
        controller.state()
    );
    assert!(controller.state().cached_snippets.is_empty());

    // An unrelated commit in the same scope must not clear the erasure gate.
    let page = controller
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 10,
            filter: Some(mneme_desktop::model::views::tables::TableFilter {
                text: "Beta".to_owned(),
            }),
            sort: None,
        })
        .expect("beta page");
    controller
        .edit_table_cell(
            &page,
            beta,
            "property:owner",
            mneme_core::Value::string("carol"),
        )
        .expect("unrelated table commit");
    assert!(controller.state().unavailable.is_some());
    assert_eq!(controller.draft_source(), "");
    assert!(
        !mneme_desktop::model::views::runtime::preview_label(controller.state()).contains("edited"),
        "{}",
        mneme_desktop::model::views::runtime::preview_label(controller.state())
    );
    assert!(matches!(
        controller.set_draft("must not become visible"),
        Err(mneme_desktop::model::UiError::Denied)
    ));
}

#[test]
fn forget_drops_the_retained_draft_and_every_snippet() {
    let harness = Harness::new();
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\nsecret words\n")
        .expect("draft");
    let drafts = mneme_desktop::model::views::persistence::DraftStore::new(&harness.root);
    assert!(drafts.load(harness.document).expect("load").is_some());
    let candidate = controller
        .available_drafts()
        .expect("session candidate")
        .candidates
        .into_iter()
        .find(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final
        })
        .expect("persisted session draft");
    let session_directory = candidate
        .path()
        .parent()
        .expect("session directory")
        .to_path_buf();
    let session_temporary =
        candidate.artifact_path(mneme_desktop::model::views::persistence::DraftArtifact::Temporary);
    let session_quarantine = candidate
        .artifact_path(mneme_desktop::model::views::persistence::DraftArtifact::Quarantined);
    let owner_lock = session_directory.join(".owner.lock");
    std::fs::write(&session_temporary, b"session interrupted bytes").expect("session temporary");
    std::fs::write(&session_quarantine, b"session quarantined bytes").expect("session quarantine");
    let draft_directory = harness.root.join(".mneme-ui/drafts");
    let legacy_temporary = draft_directory.join(format!("{}.json.tmp", harness.document.to_hex()));
    let legacy_quarantine =
        draft_directory.join(format!("{}.json.corrupt", harness.document.to_hex()));
    std::fs::write(&legacy_temporary, b"interrupted draft bytes").expect("temporary artifact");
    std::fs::write(&legacy_quarantine, b"quarantined draft bytes").expect("quarantine artifact");
    let other_document = "fedcba9876543210fedcba9876543210";
    let other_session = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let unrelated = draft_directory
        .join(other_document)
        .join(other_session)
        .join("00000000000000000001.json");
    std::fs::create_dir_all(unrelated.parent().expect("unrelated session"))
        .expect("unrelated session directory");
    std::fs::write(
        unrelated
            .parent()
            .expect("unrelated session")
            .join(".owner.lock"),
        b"",
    )
    .expect("unrelated owner lock");
    std::fs::write(&unrelated, b"unrelated document draft").expect("unrelated draft");
    let source = document_source(&harness.root, harness.document);
    let receipt = forget_source_with_outcome(&harness.root, source, "ui-forget-draft");
    controller.refresh().expect_err("suppressed view");
    assert!(controller.state().draft.is_none());
    assert!(receipt.physical_cleanup_complete, "{receipt:?}");
    assert!(
        drafts.load(harness.document).expect("load").is_none(),
        "the retained draft must not outlive its source"
    );
    assert!(
        !legacy_temporary.exists(),
        "post-flush temporary must be purged"
    );
    assert!(
        !legacy_quarantine.exists(),
        "quarantined bytes must be purged"
    );
    assert!(
        !candidate.path().exists(),
        "the selected session final must be purged"
    );
    assert!(
        !session_temporary.exists(),
        "session temporary must be purged"
    );
    assert!(
        !session_quarantine.exists(),
        "session quarantine must be purged"
    );
    assert!(
        !owner_lock.exists(),
        "session ownership metadata is in the participant inventory"
    );
    let is_target_session_tree_empty = std::fs::read_dir(
        session_directory.parent().expect("document directory"),
    )
    .is_ok_and(|mut sessions| {
        sessions.all(|session| {
            session.is_ok_and(|session| {
                std::fs::read_dir(session.path()).is_ok_and(|mut entries| entries.next().is_none())
            })
        })
    });
    assert!(
        is_target_session_tree_empty,
        "all target session artifacts must be gone"
    );
    assert_eq!(
        std::fs::read(&unrelated).expect("unrelated bytes"),
        b"unrelated document draft"
    );
    assert!(controller.state().cached_snippets.is_empty());
    assert!(controller.state().cached_rows.is_empty());
}

#[test]
fn production_quarantine_bytes_are_covered_by_the_forget_receipt() {
    let harness = Harness::new();
    let directory = harness.root.join(".mneme-ui/drafts");
    std::fs::create_dir_all(&directory).expect("draft directory");
    let final_path = directory.join(format!("{}.json", harness.document.to_hex()));
    let secret = b"{\"source\":\"recoverable quarantined phrase\"";
    std::fs::write(&final_path, secret).expect("malformed draft bytes");

    let controller = harness.open();
    assert!(controller.state().draft.is_none());
    assert!(
        controller
            .state()
            .diagnostics
            .iter()
            .any(|message| message.contains("quarantined")),
        "the production open path reports its quarantine"
    );
    let quarantined = directory.join(format!("{}.json.corrupt", harness.document.to_hex()));
    assert_eq!(
        std::fs::read(&quarantined).expect("quarantined bytes"),
        secret
    );

    let source = document_source(&harness.root, harness.document);
    let receipt = forget_source_with_outcome(&harness.root, source, "ui-forget-quarantined-draft");
    let is_filesystem_clear = !final_path.exists() && !quarantined.exists();
    assert_eq!(
        receipt.physical_cleanup_complete, is_filesystem_clear,
        "the receipt must agree with an independent check of actual quarantined bytes: {receipt:?}"
    );
    assert!(
        is_filesystem_clear,
        "quarantined bytes remain after forgetting"
    );
}

#[test]
fn forgetting_after_a_flushed_session_temporary_removes_the_crash_artifact() {
    use std::io::Write as _;

    let harness = Harness::new();
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\npost-flush crash payload\n")
        .expect("persist draft");
    let candidate = controller
        .available_drafts()
        .expect("session candidate")
        .candidates
        .into_iter()
        .find(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final
        })
        .expect("persisted session draft");
    let bytes = std::fs::read(candidate.path()).expect("production serialized draft");
    let temporary =
        candidate.artifact_path(mneme_desktop::model::views::persistence::DraftArtifact::Temporary);
    std::fs::remove_file(candidate.path()).expect("simulate interruption before rename");
    let mut writer = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .expect("unique session temporary");
    writer.write_all(&bytes).expect("write serialized bytes");
    writer.sync_all().expect("flush temporary bytes");
    drop(writer);
    let session_directory = temporary.parent().expect("session directory").to_path_buf();
    drop(controller);

    let source = document_source(&harness.root, harness.document);
    let receipt =
        forget_source_with_outcome(&harness.root, source, "ui-forget-flushed-session-temp");
    let is_target_artifact_cleanup_complete = !temporary.exists()
        && !session_directory.join(".owner.lock").exists()
        && std::fs::read_dir(session_directory.parent().expect("document directory")).is_ok_and(
            |mut sessions| {
                sessions.all(|session| {
                    session.is_ok_and(|session| {
                        std::fs::read_dir(session.path())
                            .is_ok_and(|mut entries| entries.next().is_none())
                    })
                })
            },
        );
    assert_eq!(
        receipt.physical_cleanup_complete, is_target_artifact_cleanup_complete,
        "the receipt must agree with independent session-tree inspection: {receipt:?}"
    );
    assert!(
        is_target_artifact_cleanup_complete,
        "flushed temporary bytes remain after forgetting"
    );
}

#[test]
fn unknown_session_artifacts_keep_cleanup_incomplete() {
    let harness = Harness::new();
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\nknown session payload\n")
        .expect("draft");
    let candidate = controller
        .available_drafts()
        .expect("session inventory")
        .candidates
        .into_iter()
        .find(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final
        })
        .expect("session candidate");
    let unknown = candidate
        .path()
        .parent()
        .expect("session directory")
        .join("unrecognized-payload.bin");
    let bytes = b"unknown retained text bytes";
    std::fs::write(&unknown, bytes).expect("unknown artifact");
    drop(controller);

    let source = document_source(&harness.root, harness.document);
    let receipt = forget_source_with_outcome(&harness.root, source, "ui-forget-unknown-draft-file");
    assert!(
        !receipt.physical_cleanup_complete,
        "an unknown session child must prevent a complete receipt: {receipt:?}"
    );
    assert_eq!(
        std::fs::read(&unknown).expect("preserved unknown bytes"),
        bytes
    );
}

#[cfg(unix)]
#[test]
fn symlinked_session_directory_is_not_followed_or_reported_complete() {
    let harness = Harness::new();
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\npath escape payload\n")
        .expect("draft");
    let candidate = controller
        .available_drafts()
        .expect("session inventory")
        .candidates
        .into_iter()
        .find(|candidate| {
            candidate.artifact == mneme_desktop::model::views::persistence::DraftArtifact::Final
        })
        .expect("session candidate");
    let session_id = candidate.session_id.clone().expect("session identity");
    let document_directory = harness
        .root
        .join(".mneme-ui/drafts")
        .join(harness.document.to_hex());
    let escaped = harness.root.join("working/escaped-draft-tree");
    let escaped_session = escaped.join(&session_id);
    std::fs::create_dir_all(&escaped_session).expect("escaped session");
    let escaped_final = escaped_session.join("00000000000000000001.json");
    let bytes = std::fs::read(candidate.path()).expect("draft bytes");
    std::fs::write(&escaped_final, &bytes).expect("escaped final");
    std::fs::write(escaped_session.join(".owner.lock"), b"").expect("escaped owner lock");

    std::fs::remove_dir_all(&document_directory).expect("remove owned test session directory");
    std::os::unix::fs::symlink(&escaped, &document_directory).expect("participant path symlink");
    assert!(
        controller
            .set_draft("= Cedar Notes\n\nrefuse escaped write\n")
            .is_err(),
        "a session write must refuse the symlinked participant path"
    );
    assert!(
        !mneme_desktop::model::views::persistence::DraftStore::new(&harness.root)
            .discover(harness.document)
            .complete,
        "an escaped draft root is an incomplete inventory"
    );
    drop(controller);
    let source = document_source(&harness.root, harness.document);
    let receipt = forget_source_with_outcome(&harness.root, source, "ui-forget-symlink-draft");

    assert!(
        !receipt.physical_cleanup_complete,
        "an escaped participant root must keep the receipt incomplete: {receipt:?}"
    );
    assert_eq!(std::fs::read(&escaped_final).expect("outside bytes"), bytes);
    assert!(
        std::fs::symlink_metadata(&document_directory)
            .expect("participant symlink")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn stale_editor_cannot_recreate_draft_bytes_after_the_forget_barrier() {
    let harness = Harness::new();
    let mut stale_editor = harness.open();
    let source = document_source(&harness.root, harness.document);
    forget_source(&harness.root, source, "ui-forget-before-stale-draft");

    assert!(
        stale_editor
            .set_draft("= Cedar Notes\n\nforbidden stale resurrection\n")
            .is_err(),
        "a controller pinned before forgetting must fail its generation fence"
    );
    let draft_directory = harness.root.join(".mneme-ui/drafts");
    let is_payload_cleanup_complete = match std::fs::read_dir(&draft_directory) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    };
    assert!(
        is_payload_cleanup_complete,
        "the stale controller must not recreate any draft payload"
    );
}

#[test]
fn a_failed_save_leaves_the_working_file_at_the_committed_source() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let committed = controller.state().source.clone();
    controller
        .set_draft("= Cedar Notes\n:entity-id!:\n")
        .expect("invalid draft persists");
    controller
        .save_draft()
        .expect_err("invalid draft is refused");
    let working = std::fs::read_to_string(harness.root.join("working/docs/notes.adoc"))
        .expect("working file");
    assert_eq!(working, committed);

    // The rejected text is not reported as an external edit of the note.
    let fixed = format!(
        "= Cedar Notes\n:entity-id: {}\n\nfixed body\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    controller.set_draft(fixed.as_str()).expect("fixed draft");
    let outcome = controller
        .save_draft()
        .expect("save after a rejected draft");
    assert!(outcome.status.starts_with("committed"), "{outcome:?}");
    assert_eq!(
        std::fs::read_to_string(harness.root.join("working/docs/notes.adoc"))
            .expect("working file"),
        fixed
    );
}

#[test]
fn saving_earlier_content_again_is_a_new_command() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let first = format!(
        "= Cedar Notes\n:entity-id: {}\n\nfirst body\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    let second = format!(
        "= Cedar Notes\n:entity-id: {}\n\nsecond body\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    controller.set_draft(first.as_str()).expect("first draft");
    controller.save_draft().expect("save first");
    controller.set_draft(second.as_str()).expect("second draft");
    controller.save_draft().expect("save second");
    controller
        .set_draft(first.as_str())
        .expect("reverted draft");
    let outcome = controller
        .save_draft()
        .expect("save the earlier text again");
    assert!(outcome.status.starts_with("committed"), "{outcome:?}");
    assert_eq!(
        harness.open().state().source,
        first,
        "the committed source is the text that was saved last"
    );
}

#[test]
fn a_typed_property_keeps_its_type_and_read_only_values_are_refused() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let selection = selection_for(&controller, mneme_core::fixtures::entity_id());
    let error = controller
        .edit_property(&selection, "nested", mneme_core::Value::string("[1]"))
        .expect_err("a read-only typed property cannot become a string");
    assert!(matches!(error, mneme_desktop::model::UiError::State(_)));
    let control = controller
        .projection()
        .expect("projection")
        .entities
        .into_iter()
        .flat_map(|entity| entity.editable_properties)
        .find(|control| control.name == "nested")
        .expect("nested control");
    assert!(!control.editable);
    assert_eq!(
        control.value,
        mneme_core::Value::sequence(vec![mneme_core::Value::integer(1)])
    );

    // An existing scalar property keeps its own type too.
    let selection = selection_for(&controller, mneme_core::fixtures::entity_id());
    controller
        .edit_property(&selection, "owner", mneme_core::Value::string("alice"))
        .expect("add a string property");
    let selection = selection_for(&controller, mneme_core::fixtures::entity_id());
    let error = controller
        .edit_property(&selection, "owner", mneme_core::Value::Boolean(true))
        .expect_err("a string property cannot become a boolean");
    assert!(matches!(error, mneme_desktop::model::UiError::State(_)));
    let owner = controller
        .projection()
        .expect("projection")
        .entities
        .into_iter()
        .flat_map(|entity| entity.editable_properties)
        .find(|control| control.name == "owner")
        .expect("owner control");
    assert_eq!(owner.value, mneme_core::Value::string("alice"));
}

#[test]
fn edits_reload_the_committed_source_they_relabel() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let external = format!(
        "= Cedar Notes\n:entity-id: {}\n\nExternal body.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    let mut other = harness.open();
    other.set_draft(external.as_str()).expect("external draft");
    other.save_draft().expect("external save");

    let selection = selection_for(&controller, mneme_core::fixtures::entity_id());
    let outcome = controller
        .edit_property(&selection, "owner", mneme_core::Value::string("carol"))
        .expect("property edit at the head");
    assert_eq!(controller.state().source, external);
    assert_eq!(controller.state().revision, outcome.revision);

    let page = controller
        .table(&mneme_desktop::model::views::tables::TableQuery {
            offset: 0,
            limit: 10,
            filter: None,
            sort: None,
        })
        .expect("table");
    controller
        .edit_table_cell(
            &page,
            mneme_core::fixtures::entity_id(),
            "property:owner",
            mneme_core::Value::string("dana"),
        )
        .expect("table edit");
    assert_eq!(
        controller
            .table(&mneme_desktop::model::views::tables::TableQuery {
                offset: 0,
                limit: 10,
                filter: None,
                sort: None,
            })
            .expect("page")
            .cell(mneme_core::fixtures::entity_id(), "property:owner")
            .expect("owner cell")
            .display,
        "dana"
    );
    assert_eq!(controller.state().source, external);
    assert!(
        controller.panel_is_current(
            &mneme_desktop::model::views::ViewMetadata::capture(
                &test_workspace(&harness.root),
                &scope()
            )
            .expect("metadata")
        ),
        "a reloaded document is labelled with its own revision"
    );
}

#[test]
fn a_stale_component_selection_is_refused_without_a_mutation() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let stale = selection_for(&controller, mneme_core::fixtures::entity_id());
    let external = format!(
        "= Cedar Notes\n:entity-id: {}\n\nExternal body.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    let mut other = harness.open();
    other.set_draft(external.as_str()).expect("external draft");
    other.save_draft().expect("external save");

    let error = controller
        .edit_property(&stale, "owner", mneme_core::Value::string("dave"))
        .expect_err("a stale selection is refused");
    assert!(matches!(error, mneme_desktop::model::UiError::Conflict(_)));
    let owner = controller
        .projection()
        .expect("projection")
        .entities
        .into_iter()
        .flat_map(|entity| entity.editable_properties)
        .find(|control| control.name == "owner");
    assert!(owner.is_none_or(|control| control.value != mneme_core::Value::string("dave")));
}

#[test]
fn a_draft_behind_an_unrelated_commit_rebases_instead_of_stranding() {
    let harness = Harness::new();
    let mut controller = harness.open();
    let rebased = format!(
        "= Cedar Notes\n:entity-id: {}\n\nnew words\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    controller.set_draft(rebased.as_str()).expect("draft");
    assert!(controller.draft_behind().expect("head").is_none());
    add_entity(&harness.root, 0x31, "Unrelated", "erin", 4);
    let behind = controller.draft_behind().expect("behind");
    assert!(behind.is_some(), "an unrelated commit moves the base");
    let outcome = controller.save_draft().expect("save after a rebase");
    assert!(outcome.status.starts_with("committed"), "{outcome:?}");
    assert_eq!(controller.state().source, rebased);
}

#[test]
fn a_torn_draft_is_quarantined_and_reported() {
    let harness = Harness::new();
    let drafts = mneme_desktop::model::views::persistence::DraftStore::new(&harness.root);
    let directory = harness.root.join(".mneme-ui").join("drafts");
    std::fs::create_dir_all(&directory).expect("draft directory");
    let path = directory.join(format!("{}.json", harness.document.to_hex()));
    std::fs::write(&path, b"{").expect("torn draft");

    let controller = harness.open();
    assert!(controller.state().draft.is_none());
    assert!(
        controller
            .state()
            .diagnostics
            .iter()
            .any(|line| line.contains("quarantined")),
        "{:?}",
        controller.state().diagnostics
    );
    assert!(!path.exists());
    assert!(
        directory
            .join(format!("{}.json.corrupt", harness.document.to_hex()))
            .exists()
    );
    assert!(drafts.load(harness.document).expect("load").is_none());
}

#[test]
fn a_draft_that_conflicts_can_be_discarded_or_saved_as_a_copy() {
    let harness = Harness::new();
    let mut controller = harness.open();
    controller
        .set_draft("= Cedar Notes\n\nlocal words\n")
        .expect("draft");
    let external = format!(
        "= Cedar Notes\n:entity-id: {}\n\nExternal body.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    let mut other = harness.open();
    other.set_draft(external.as_str()).expect("external draft");
    other.save_draft().expect("external save");

    let error = controller
        .rebase_draft()
        .expect_err("the committed source changed");
    assert!(matches!(error, mneme_desktop::model::UiError::Conflict(_)));
    let copy = controller
        .save_draft_as_copy()
        .expect("conflict copy is committed");
    assert_ne!(copy, harness.document);
    assert!(controller.state().draft.is_none());
    assert_eq!(
        harness.open().state().source,
        external,
        "the conflict copy never overwrites the committed note"
    );
    let copy_source =
        mneme_desktop::model::WorkspaceController::open(&harness.root, "ui-test", scope(), copy)
            .expect("open copy")
            .state()
            .source
            .clone();
    assert_eq!(copy_source, "= Cedar Notes\n\nlocal words\n");

    controller
        .set_draft("= Cedar Notes\n\ndiscard me\n")
        .expect("draft");
    controller.discard_draft().expect("discard");
    assert!(controller.state().draft.is_none());
}

#[test]
fn startup_recovery_runs_when_the_controller_opens_the_workspace() {
    let harness = Harness::new();
    let staging = harness.root.join(mneme_store::payload::STAGING_DIRECTORY);
    std::fs::create_dir_all(&staging).expect("staging");
    let orphan = staging.join(".mneme-tmp-orphan");
    std::fs::write(&orphan, b"partial").expect("orphan");
    let controller = harness.open();
    assert!(
        !orphan.exists(),
        "opening the controller recovers the workspace"
    );
    assert!(controller.state().recovery.is_none());
    assert_eq!(controller.state().status, "ready");
}

#[test]
fn controllers_sharing_one_record_cache_read_and_share_committed_writes() {
    let harness = Harness::new();
    let cache = mneme_store::SharedRecordCache::new();
    let mut first = mneme_desktop::model::WorkspaceController::open_shared(
        &harness.root,
        "ui-test",
        scope(),
        harness.document,
        cache.clone(),
    )
    .expect("first controller");
    let mut second = mneme_desktop::model::WorkspaceController::open_shared(
        &harness.root,
        "ui-test",
        scope(),
        harness.document,
        cache.clone(),
    )
    .expect("second controller");
    assert_eq!(first.state().source, second.state().source);
    assert_eq!(first.state().revision, second.state().revision);
    assert_eq!(first.state().title, second.state().title);
    assert_eq!(
        first.state().cached_rows.len(),
        second.state().cached_rows.len()
    );

    // A draft written through one controller is on disk, so a controller opened
    // later through the same cache sees it.
    let draft = "= Cedar Notes\n\nWritten through the first controller.\n";
    first.set_draft(draft).expect("draft");
    let mut reopened = mneme_desktop::model::WorkspaceController::open_shared(
        &harness.root,
        "ui-test",
        scope(),
        harness.document,
        cache.clone(),
    )
    .expect("reopened controller");
    assert_eq!(reopened.draft_source(), draft);

    // A commit made through the shared cache is visible to the other
    // controller: a shared verified-record fact must never hide a later commit.
    let outcome = reopened.save_draft().expect("save through the cache");
    second.refresh().expect("refresh");
    assert_eq!(second.state().source, draft);
    assert_eq!(second.state().revision, outcome.revision);
    assert_eq!(
        mneme_desktop::model::WorkspaceController::open_shared(
            &harness.root,
            "ui-test",
            scope(),
            harness.document,
            cache,
        )
        .expect("third controller")
        .state()
        .source,
        draft
    );
}

#[test]
fn draft_review_late_controller_adoption_keeps_only_the_newest_owned_text() {
    let harness = Harness::new();
    let mut editor = harness.open();
    editor
        .set_draft("= Cedar Notes\n\nolder save\n")
        .expect("older draft");
    let mut background = editor.clone();
    let newest = "= Cedar Notes\n\nnewer typed text\n";
    editor.set_draft(newest).expect("newer draft");
    background.save_draft().expect("background save");
    background
        .set_draft(newest)
        .expect("preserve typing when adopting completion");
    drop(editor);
    drop(background);

    let mut restarted = harness.open();
    assert_eq!(restarted.draft_source(), newest);
    let inventory = restarted.available_drafts().expect("inventory");
    assert!(inventory.complete);
    assert_eq!(inventory.candidates.len(), 1);
    assert_eq!(inventory.candidates[0].draft.source, newest);
    restarted.discard_draft().expect("discard newest");
    drop(restarted);
    assert!(
        harness.open().state().draft.is_none(),
        "an older owned version must not return"
    );
}

#[test]
fn draft_review_recovery_after_discard_consumes_the_exact_abandoned_version() {
    let harness = Harness::new();
    let mut abandoned = harness.open();
    let mut editor = harness.open();
    let recovered = "= Cedar Notes\n\nabandoned text to recover\n";
    abandoned.set_draft(recovered).expect("abandoned draft");
    let candidate = abandoned
        .available_drafts()
        .expect("inventory")
        .candidates
        .remove(0);
    drop(abandoned);
    editor
        .set_draft("= Cedar Notes\n\nthrowaway local draft\n")
        .expect("owned draft");
    editor.discard_draft().expect("discard owned draft");
    editor
        .recover_draft(&candidate)
        .expect("recover abandoned session");
    editor.save_draft().expect("save recovered text");
    assert!(
        !candidate.path().exists(),
        "the claimed original must not remain after saving"
    );
    drop(editor);
    let restarted = harness.open();
    assert_eq!(restarted.state().source, recovered);
    assert!(
        restarted.state().draft.is_none(),
        "the consumed candidate must not be rediscovered"
    );
}

struct BarrierAfterCommit {
    root: std::path::PathBuf,
    fired: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl mneme_store::FaultInjector for BarrierAfterCommit {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        if point == mneme_store::FaultPoint::AfterCommit
            && !self.fired.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            let mut workspace = mneme_store::Workspace::open(
                &self.root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .expect("postcommit workspace");
            workspace
                .advance_eligibility_barrier()
                .expect("postcommit generation advance");
        }
        false
    }
}

fn controller_with_postcommit_barrier(
    harness: &Harness,
) -> (
    mneme_desktop::model::WorkspaceController,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let controller = mneme_desktop::model::WorkspaceController::open_with_config(
        &harness.root,
        "ui-test",
        scope(),
        harness.document,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(BarrierAfterCommit {
                root: harness.root.clone(),
                fired: fired.clone(),
            }),
        ),
    )
    .expect("controller with postcommit barrier");
    (controller, fired)
}

#[test]
fn draft_review_committed_save_survives_a_later_generation_advance() {
    let harness = Harness::new();
    let (mut editor, fired) = controller_with_postcommit_barrier(&harness);
    let text = "= Cedar Notes\n\ncommitted before barrier\n";
    editor.set_draft(text).expect("draft");
    let outcome = editor
        .save_draft()
        .expect("committed save remains successful");
    assert!(fired.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(editor.state().source, text);
    assert_eq!(editor.state().revision, outcome.revision);
    assert!(editor.state().draft.is_none());
    assert!(
        editor
            .available_drafts()
            .expect("inventory")
            .candidates
            .is_empty()
    );
    assert_eq!(harness.open().state().source, text);
}

#[test]
fn draft_review_committed_conflict_copy_survives_a_later_generation_advance() {
    let harness = Harness::new();
    let (mut editor, fired) = controller_with_postcommit_barrier(&harness);
    let original = editor.state().source.clone();
    let text = "= Cedar Notes\n\nconflict copy before barrier\n";
    editor.set_draft(text).expect("draft");
    let copied = editor
        .save_draft_as_copy()
        .expect("committed conflict copy remains successful");
    assert!(fired.load(std::sync::atomic::Ordering::SeqCst));
    assert_ne!(copied, harness.document);
    assert!(editor.state().draft.is_none());
    let copy =
        mneme_desktop::model::WorkspaceController::open(&harness.root, "ui-test", scope(), copied)
            .expect("open committed conflict copy");
    assert_eq!(copy.state().source, text);
    assert_eq!(harness.open().state().source, original);
}
