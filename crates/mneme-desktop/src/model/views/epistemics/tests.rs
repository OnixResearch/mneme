//! Model-level checks of the time-travel adapter's internals: the timeline
//! scan's removal bound, exact-revision withdrawal and the refusals a caller
//! may show.

use super::*;

/// Record `index` of a test family, as a manifest entry.
fn removed(index: u32) -> mneme_store::ManifestRecord {
    let mut bytes = [0x5a_u8; 16];
    for (slot, byte) in bytes.iter_mut().zip(index.to_be_bytes()) {
        *slot = byte;
    }
    mneme_store::ManifestRecord {
        record_id: mneme_core::RecordId::from_bytes(bytes),
        revision_id: mneme_core::RevisionId::from_bytes(bytes),
        kind: mneme_core::RecordKind::Assertion,
    }
}

fn revision(byte: u8) -> mneme_core::WorkspaceRevisionId {
    mneme_core::WorkspaceRevisionId::from_bytes([byte; 16])
}

/// A commit at `sequence` removing records `range` and adding nothing.
fn removal(sequence: u64, range: std::ops::Range<u32>) -> mneme_store::RevisionDelta {
    mneme_store::RevisionDelta {
        from_revision: revision(1),
        to_revision: revision(2),
        from_sequence: sequence.saturating_sub(1),
        to_sequence: sequence,
        to_parent: None,
        to_manifest_digest: mneme_core::ContentDigest::of_source_bytes(b""),
        eligibility_generation: 0,
        removed: range.map(removed).collect(),
        added: Vec::new(),
        forgotten_identities: std::collections::BTreeSet::new(),
        forgotten_revisions: std::collections::BTreeSet::new(),
    }
}

/// The scan after one commit per `(first, end)` pair, each removing records
/// `first..end`.
fn remembered(commits: &[(u32, u32)]) -> Scan {
    commits
        .iter()
        .zip(1_u64..)
        .fold(Scan::default(), |scan, ((first, end), sequence)| {
            scan.remember((sequence, revision(3)), &removal(sequence, *first..*end))
        })
}

#[test]
fn a_commit_that_exactly_fills_the_removal_bound_is_remembered_whole() {
    let scan = remembered(&[(0, MAX_PENDING_REMOVALS)]);
    assert_eq!(scan.pending.len(), 4096);
    assert!(!scan.is_overflowed);
    assert!(!scan.newest().1);
}

#[test]
fn one_removal_past_the_bound_is_never_remembered() {
    let scan = remembered(&[(0, MAX_PENDING_REMOVALS.saturating_add(1))]);
    assert_eq!(scan.pending.len(), 4096);
    assert!(scan.is_overflowed);
    assert!(scan.newest().1, "an unattributed removal may hide a stop");
}

#[test]
fn a_commit_wider_than_the_room_left_is_bounded_per_record() {
    let scan = remembered(&[(0, 4000), (4000, 4200)]);
    assert_eq!(scan.pending.len(), 4096);
    assert!(scan.is_overflowed);
    assert_eq!(scan.removals.len(), 2);
}

#[test]
fn the_same_records_removed_by_many_commits_are_charged_per_commit() {
    let scan = remembered(&[(0, 2048), (0, 2048), (0, 1)]);
    assert_eq!(scan.pending.len(), 2048, "only 2048 records wait");
    assert_eq!(scan.waiting, MAX_PENDING_REMOVALS);
    assert!(
        scan.is_overflowed,
        "a third removal of a waiting record is past the bound"
    );
    assert!(scan.newest().1);
}

#[test]
fn attributing_a_record_releases_every_pair_it_held() {
    let scan = remembered(&[(0, 2), (0, 2)]);
    assert_eq!(scan.waiting, 4);
    let first = removed(0).record_id;
    let scan = scan.attribute(&[first]);
    assert_eq!(scan.waiting, 2);
    assert_eq!(scan.stops.len(), 2, "both removals are the scope's");
}

#[test]
fn an_unsupported_ledger_layout_is_refused_without_its_version() {
    let layout = mneme_store::Failure::UnsupportedLayout(
        "ledger layout version 99 is not supported".to_owned(),
    );
    assert_eq!(
        public(crate::model::UiError::Store(layout)).to_string(),
        "UI state: the workspace ledger is missing or has a layout this reader does not support"
    );
}

#[test]
fn a_withholding_engine_failure_stays_withholding_without_its_detail() {
    let pending = mneme_store::Failure::MissingRetentionState {
        reason: "restore operation 1234 is pending".to_owned(),
    };
    let refusal = public(crate::model::UiError::Store(pending));
    assert!(crate::notes::catalog::withholds_index(&refusal));
    assert_eq!(
        refusal.to_string(),
        "conflict: the workspace withheld the time-travel view"
    );
}

/// A suppression of `target`, at `revision` or every revision.
fn suppression(
    target: mneme_core::RecordId,
    revision: Option<mneme_core::RevisionId>,
    mode: mneme_store::SuppressionMode,
) -> mneme_store::RetentionSuppression {
    mneme_store::RetentionSuppression {
        operation_id: "test".to_owned(),
        target,
        revision,
        target_kind: "source".to_owned(),
        mode,
        content_digest: None,
        generation: 1,
    }
}

/// Revision `byte` of the test record.
fn envelope(byte: u8) -> mneme_core::RecordEnvelope {
    mneme_core::RecordEnvelope {
        record_id: mneme_core::RecordId::from_bytes([0x5b; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([byte; 16]),
        ..mneme_core::fixtures::entity()
    }
}

#[test]
fn a_withdrawal_naming_one_revision_leaves_the_others_eligible() {
    let (first, second) = (envelope(1), envelope(2));
    let exact = Withheld::of(&[suppression(
        first.record_id,
        Some(first.revision_id),
        mneme_store::SuppressionMode::Withdrawn,
    )]);
    assert!(exact.is_withdrawn(&first));
    assert!(!exact.is_withdrawn(&second));
    let whole = Withheld::of(&[suppression(
        first.record_id,
        None,
        mneme_store::SuppressionMode::Withdrawn,
    )]);
    assert!(whole.is_withdrawn(&second));
    let forgotten = Withheld::of(&[suppression(
        first.record_id,
        Some(first.revision_id),
        mneme_store::SuppressionMode::Forgotten,
    )]);
    assert!(
        forgotten.is_forgotten(second.record_id),
        "forgetting stays identity-wide"
    );
}

/// A workspace with one note in `project:cedar`, and a reader of it.
fn vault() -> (tempfile::TempDir, super::super::runtime::ViewReader) {
    let temp = tempfile::tempdir().expect("temp");
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    mneme_store::Workspace::create(temp.path(), config).expect("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let vault = crate::notes::Vault::open(temp.path(), "ui-test", scope);
    vault
        .create_note("Alpha", mneme_notes::Format::AsciiDoc)
        .expect("alpha");
    let reader = vault.view_reader();
    (temp, reader)
}

#[test]
fn a_usable_key_tree_present_only_while_a_view_was_collected_refuses_its_publication() {
    let (temp, reader) = vault();
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("an empty key tree");
    let view = explore(&reader, &Request::default()).expect("a view under the empty tree");
    let original = temp.path().join("keytree-original");
    std::fs::rename(&keys, &original).expect("the empty tree steps aside");
    std::fs::create_dir(&keys).expect("a usable tree takes its place");
    std::fs::write(keys.join("scope.sqlite3"), b"key").expect("its key database");
    std::fs::remove_dir_all(&keys).expect("the usable tree goes");
    std::fs::rename(&original, &keys).expect("the original empty tree returns");
    let refusal = recheck(&reader, view.custody()).expect_err("publication is refused");
    assert!(!crate::notes::catalog::withholds_index(&refusal));
    assert_eq!(
        refusal.to_string(),
        "UI state: the workspace directory changed around its encryption key tree, so the \
         time-travel view's key custody cannot be confirmed"
    );
}

#[test]
fn a_key_tree_replaced_by_a_regular_file_is_withheld_with_fixed_words() {
    let (temp, reader) = vault();
    let keys = temp.path().join(mneme_store::keytree::KEYTREE_DIRECTORY);
    std::fs::create_dir(&keys).expect("a key tree");
    let view = explore(&reader, &Request::default()).expect("a view under the key tree");
    std::fs::remove_dir(&keys).expect("the key tree goes");
    std::fs::write(&keys, b"not a tree").expect("a file takes its place");
    let refusal = recheck(&reader, view.custody()).expect_err("the view is withheld");
    assert!(crate::notes::catalog::withholds_index(&refusal));
    assert_eq!(
        refusal.to_string(),
        "conflict: the encryption key tree changed since the time-travel view was read"
    );
    let cold = explore(&reader, &Request::default()).expect_err("a cold read refuses");
    assert_eq!(
        cold.to_string(),
        "UI state: time-travel custody: the key tree is not a plain directory"
    );
}

#[test]
fn recheck_guarded_blocks_exclusive_writers_until_dropped() {
    let (temp, reader) = vault();
    let view = explore(&reader, &Request::default()).expect("initial exploration");
    let guard = recheck_guarded(&reader, view.custody()).expect("custody guard");
    let lock = std::fs::File::open(temp.path().join(mneme_store::coordinator::LOCK_FILE))
        .expect("workspace lock");
    assert!(matches!(
        lock.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    let started = std::sync::Arc::new(std::sync::Barrier::new(2));
    let writer_started = std::sync::Arc::clone(&started);
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    let root = temp.path().to_path_buf();
    let writer = std::thread::spawn(move || {
        writer_started.wait();
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let ok = mneme_store::Workspace::open_restored(&root, config).is_ok();
        done_tx.send(ok).expect("test receives writer outcome");
        ok
    });
    started.wait();
    assert!(
        done_rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_err(),
        "open_restored landed while the read-only custody guard was held"
    );
    assert!(!writer.is_finished());
    drop(guard);
    assert!(writer.join().expect("writer did not panic"));
    assert!(done_rx.recv().expect("writer outcome"));
    let refusal = recheck(&reader, view.custody()).expect_err("pending restore withholds view");
    assert!(crate::notes::catalog::withholds_index(&refusal));
}

#[test]
fn explore_holds_custody_guard_across_collection_blocking_exclusive_writers() {
    let (temp, reader) = vault();
    let root = temp.path().to_path_buf();
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let mut writer_ws =
        mneme_store::Workspace::open(&root, config).expect("writable workspace handle");
    let contender = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = std::rc::Rc::clone(&contender);
    DURING_COLLECTION.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let lock = std::fs::File::open(root.join(mneme_store::coordinator::LOCK_FILE))
                .expect("workspace lock");
            assert!(matches!(
                lock.try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            ));
            let started = std::sync::Arc::new(std::sync::Barrier::new(2));
            let writer_started = std::sync::Arc::clone(&started);
            let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
            let writer = std::thread::spawn(move || {
                writer_started.wait();
                let ok = writer_ws.advance_eligibility_barrier().is_ok();
                done_tx.send(ok).expect("test receives writer outcome");
                ok
            });
            started.wait();
            assert!(
                done_rx
                    .recv_timeout(std::time::Duration::from_millis(100))
                    .is_err(),
                "advance_eligibility_barrier landed while explore held its custody guard"
            );
            assert!(!writer.is_finished());
            *slot.borrow_mut() = Some((writer, done_rx));
        }));
    });
    let view = explore(&reader, &Request::default()).expect("explore served under custody guard");
    let (writer, done_rx) = contender
        .borrow_mut()
        .take()
        .expect("collection hook spawned contending writer");
    assert!(writer.join().expect("writer did not panic"));
    assert!(done_rx.recv().expect("writer outcome"));
    let refusal = recheck(&reader, view.custody()).expect_err("advanced barrier withholds view");
    assert!(crate::notes::catalog::withholds_index(&refusal));
}

fn v2_record_id(seed: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([seed; 16])
}

fn v2_revision_id(seed: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([seed; 16])
}

struct SeededV2Fixture {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    reader: super::super::runtime::ViewReader,
    source_id: mneme_core::RecordId,
    hard_core_id: mneme_core::RecordId,
    downstream_id: mneme_core::RecordId,
    drifted_bound_id: mneme_core::RecordId,
    proposed_id: mneme_core::RecordId,
}

fn seed_v2_epistemic_fixture() -> SeededV2Fixture {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().to_path_buf();
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let mut workspace = mneme_store::Workspace::create(&root, config).expect("workspace");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let entity_id = mneme_core::fixtures::entity_id();
    let entity = mneme_core::fixtures::entity();
    let entity_draft = mneme_store::RecordDraft {
        schema_version: entity.schema_version,
        kind: entity.kind,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: entity.predecessor,
        scope: scope.clone(),
        payload: entity.payload,
    };

    let source_id = v2_record_id(0x10);
    let source_rev = v2_revision_id(0x10);
    let (source_draft, source_blob) = mneme_memory::build_source(
        source_id,
        source_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Benchmark observation log.",
            media_type: "text/plain",
            entity: Some(entity_id),
            path_hint: Some("bench.txt"),
        },
    )
    .expect("source draft");

    let hard_core_id = v2_record_id(0x21);
    let downstream_id = v2_record_id(0x22);
    let drifted_bound_id = v2_record_id(0x23);
    let world_fact_id = v2_record_id(0x24);
    let obs_id = v2_record_id(0x25);
    let proposed_id = v2_record_id(0x26);
    let evidence_id = v2_record_id(0x31);
    let verdict_id = v2_record_id(0x41);
    let derivation_id = v2_record_id(0x51);

    let evidence_draft = mneme_memory::build_evidence(
        evidence_id,
        v2_revision_id(0x31),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: hard_core_id,
            source: source_id,
            source_revision: source_rev,
            span: None,
            anchor: Some("line-1"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let ev_refs = [mneme_core::Reference::local(
        evidence_id,
        mneme_core::RecordKind::Evidence,
    )];

    let hard_core_draft = mneme_memory::build_proposed_assertion(
        hard_core_id,
        v2_revision_id(0x21),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "core-assumption",
            value: mneme_core::Value::string("ledger-indexed"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "agent-alpha",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &ev_refs,
            extraction: None,
            superseded_by: None,
        },
    );

    let downstream_draft = mneme_memory::build_proposed_assertion(
        downstream_id,
        v2_revision_id(0x22),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "derived-claim",
            value: mneme_core::Value::string("fast-open"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::Inference,
            asserted_by: "agent-alpha",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );

    let envelope = mneme_datalog::ValidityEnvelope::new(vec![mneme_datalog::RegimePredicate {
        fact_key: "vault_size".to_owned(),
        op: mneme_datalog::RegimeOp::Lte,
        expected: mneme_datalog::RegimeExpected::Single(mneme_datalog::RegimeValue::integer(1_000)),
    }]);
    let bound = mneme_datalog::MetricBound {
        record_id: drifted_bound_id,
        entity: "first-journey".to_owned(),
        metric: "open_note_p95".to_owned(),
        op: mneme_datalog::BoundOp::Le,
        threshold: mneme_datalog::ScaledQuantity::integer(50, "ms"),
        regime: None,
    };
    let mut drifted_bound_draft = mneme_memory::build_proposed_assertion(
        drifted_bound_id,
        v2_revision_id(0x23),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "open_note_bound",
            value: mneme_core::Value::string("<= 50 ms"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "agent-beta",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    drifted_bound_draft.payload.insert(
        mneme_core::Symbol::from("validity-envelope"),
        envelope.to_preserves_value(),
    );
    drifted_bound_draft.payload.insert(
        mneme_core::Symbol::from("metric-bound"),
        mneme_core::Value::string(serde_json::to_string(&bound).expect("bound json")),
    );

    let world_fact_draft = mneme_memory::build_proposed_assertion(
        world_fact_id,
        v2_revision_id(0x24),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "vault_size",
            value: mneme_core::Value::integer(5_000),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "system-probe",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );

    let observation = mneme_datalog::MetricObservation {
        record_id: obs_id,
        entity: "first-journey".to_owned(),
        metric: "open_note_p95".to_owned(),
        observed: mneme_datalog::ScaledQuantity::integer(120, "ms"),
        regime: None,
        from_oracle_verdict: false,
    };
    let mut obs_draft = mneme_memory::build_proposed_assertion(
        obs_id,
        v2_revision_id(0x25),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "open_note_observed",
            value: mneme_core::Value::string("120 ms"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "bench-runner",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    obs_draft.payload.insert(
        mneme_core::Symbol::from("metric-observation"),
        mneme_core::Value::string(serde_json::to_string(&observation).expect("obs json")),
    );

    let proposed_evidence_id = v2_record_id(0x32);
    let proposed_evidence_draft = mneme_memory::build_evidence(
        proposed_evidence_id,
        v2_revision_id(0x32),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: proposed_id,
            source: source_id,
            source_revision: source_rev,
            span: None,
            anchor: Some("line-2"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let proposed_ev_refs = [mneme_core::Reference::local(
        proposed_evidence_id,
        mneme_core::RecordKind::Evidence,
    )];

    let proposed_draft = mneme_memory::build_proposed_assertion(
        proposed_id,
        v2_revision_id(0x26),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_id,
            predicate: "unaccepted-hypothesis",
            value: mneme_core::Value::string("pending-review"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "agent-gamma",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &proposed_ev_refs,
            extraction: None,
            superseded_by: None,
        },
    );

    let verdict_payload = mneme_core::OracleVerdictPayload {
        oracle_kind: "bench-verifier".to_owned(),
        artifact_digest: "sha256:0000000000000000000000000000000000000000000000000000000000000001"
            .to_owned(),
        outcome: mneme_core::OracleVerdictOutcome::Verified,
        hypothesis: mneme_core::Reference::local(hard_core_id, mneme_core::RecordKind::Assertion),
        boundary_conditions: None,
        artifact_sources: Vec::new(),
        receipt: None,
        status: mneme_core::OracleVerdictStatus::Accepted,
    };
    let verdict_draft = mneme_store::RecordDraft {
        schema_version: mneme_core::ORACLE_VERDICT_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::OracleVerdict,
        record_id: verdict_id,
        revision_id: v2_revision_id(0x41),
        predecessor: None,
        scope: scope.clone(),
        payload: verdict_payload.to_payload(),
    };

    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "ui-test".to_owned(),
            scope: scope.clone(),
            idempotency_key: "seed-v2-base".to_owned(),
            records: vec![
                entity_draft,
                source_draft,
                evidence_draft,
                proposed_evidence_draft,
                hard_core_draft,
                downstream_draft,
                drifted_bound_draft,
                world_fact_draft,
                obs_draft,
                proposed_draft,
                verdict_draft,
            ],
            source_blobs: vec![source_blob],
            publications: Vec::new(),
        })
        .expect("commit base records");

    let eval_rev = workspace.current_revision().expect("eval revision");
    let premises = [mneme_core::Reference::local(
        hard_core_id,
        mneme_core::RecordKind::Assertion,
    )];
    let derivation_draft = mneme_memory::build_derivation(
        derivation_id,
        v2_revision_id(0x51),
        &scope,
        mneme_memory::DerivationOptions {
            conclusion: downstream_id,
            premises: &premises,
            rule_id: "rule.fast-open",
            rule_version: 1,
            evaluation_revision: eval_rev,
            completeness: "complete",
        },
    );
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "ui-test".to_owned(),
            scope: scope.clone(),
            idempotency_key: "seed-v2-derivation".to_owned(),
            records: vec![derivation_draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .expect("commit derivation");

    let vault = crate::notes::Vault::open(&root, "ui-test", scope.clone());
    let reader = vault.view_reader();
    SeededV2Fixture {
        _temp: temp,
        root,
        scope,
        reader,
        source_id,
        hard_core_id,
        downstream_id,
        drifted_bound_id,
        proposed_id,
    }
}

#[test]
fn v2_signals_project_all_four_indicators_and_preserve_non_promotion() {
    let fixture = seed_v2_epistemic_fixture();
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let before_ws = mneme_store::Workspace::open_read_only(&fixture.root, config).expect("ro ws");
    let before_rev = before_ws.current_revision().expect("rev before");
    drop(before_ws);

    let view = explore(&fixture.reader, &Request::default()).expect("explore v2 fixture");

    // 1. RegimeDrifted indicator
    let drifted_node = node_id(fixture.drifted_bound_id);
    let regime = view
        .signals
        .regime_for(&drifted_node)
        .expect("drifted regime indicator");
    assert!(regime.is_drifted());
    assert_eq!(view.signals.drifted_count(), 1);
    assert!(matches!(
        &regime.state,
        v2::RegimeState::Drifted { violated_keys } if violated_keys == &vec!["vault_size".to_owned()]
    ));

    // 2. Epistemic Debt / SPOF HardCore & fragility rank
    let hard_core_node = node_id(fixture.hard_core_id);
    let downstream_node = node_id(fixture.downstream_id);
    let hard_core_debt = view
        .signals
        .debt_for(&hard_core_node)
        .expect("hard-core debt indicator");
    let downstream_debt = view
        .signals
        .debt_for(&downstream_node)
        .expect("downstream debt indicator");
    assert_eq!(hard_core_debt.role, v2::DebtRole::HardCore);
    assert!(hard_core_debt.is_spof);
    assert!(hard_core_debt.downstream_blast_radius >= 1);
    assert!(hard_core_debt.fragility_rank < downstream_debt.fragility_rank);
    assert_eq!(view.signals.spof_hard_core_count(), 1);

    // 3. Calibrated Producer Trust summary
    let alpha = view
        .signals
        .producer_for("agent-alpha")
        .expect("agent-alpha calibration summary");
    assert_eq!(alpha.sample_count, 1);
    assert!(alpha.trust_belief_milli > 0);
    assert_eq!(view.signals.calibrated_producer_count(), 1);

    // 4. Quantitative Bound Attack indicator
    let attacks = view.signals.attacks_targeting(&drifted_node);
    assert!(!attacks.is_empty());
    assert!(
        attacks
            .iter()
            .any(|attack| attack.kind == v2::BoundAttackKind::RebutsQuantitativeBound)
    );
    assert!(view.signals.bound_attack_count() >= 1);

    // Badges reflect all projected indicators.
    let drifted_badges = view.signals.node_badges(&drifted_node);
    assert!(
        drifted_badges
            .iter()
            .any(|badge| badge.label == "RegimeDrifted")
    );
    assert!(
        drifted_badges
            .iter()
            .any(|badge| badge.label.starts_with("BoundAttack"))
    );
    let hard_core_badges = view.signals.node_badges(&hard_core_node);
    assert!(
        hard_core_badges
            .iter()
            .any(|badge| badge.label.starts_with("SPOF HardCore #"))
    );

    // Non-promotion & read-only: workspace revision did not advance, and proposed
    // assertions remain ineligible / unpromoted.
    let after_config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let after_ws = mneme_store::Workspace::open_read_only(&fixture.root, after_config).expect("ro");
    let after_rev = after_ws.current_revision().expect("rev after");
    assert_eq!(after_rev, before_rev);
    let proposed_env = after_ws
        .current_record(fixture.proposed_id)
        .expect("read proposed")
        .expect("proposed exists");
    let parsed_proposed = mneme_memory::AssertionView::parse(proposed_env).expect("parse proposed");
    assert_eq!(parsed_proposed.lifecycle, mneme_core::Lifecycle::Proposed);
    let proposed_node = view
        .graph
        .node(&node_id(fixture.proposed_id))
        .expect("proposed node present");
    assert!(proposed_node.label.contains("proposed"));
    assert_eq!(
        view.graph.standing(&downstream_node),
        Some(mneme_notes::direction::epistemics::support::Standing::Unsupported)
    );
}

#[test]
fn v2_signals_respect_suppression_and_erasure_barriers() {
    let fixture = seed_v2_epistemic_fixture();
    let initial = explore(&fixture.reader, &Request::default()).expect("initial v2 explore");
    let drifted_node = node_id(fixture.drifted_bound_id);
    assert!(initial.signals.regime_for(&drifted_node).is_some());
    assert!(!initial.signals.attacks_targeting(&drifted_node).is_empty());

    // Retract the drifted bound assertion via the retention engine.
    let policy = mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: false,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    };
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let mut workspace = mneme_store::Workspace::open(&fixture.root, config).expect("workspace");
    let base = workspace.current_revision().expect("base");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: fixture.scope.clone(),
            base_revision: base,
            idempotency_key: "withdraw-drifted-bound".to_owned(),
            operation: mneme_retention::OperationKind::AssertionRetraction,
            selector: mneme_retention::Selector::Assertion(fixture.drifted_bound_id),
            effective: None,
            policy: policy.clone(),
        })
        .expect("retract drifted bound");

    // Fresh explore hides the retracted record from regime, debt, and bound-attack signals.
    let after_withdraw = explore(&fixture.reader, &Request::default()).expect("re-explore");
    assert!(after_withdraw.signals.regime_for(&drifted_node).is_none());
    assert!(after_withdraw.signals.debt_for(&drifted_node).is_none());
    assert!(
        after_withdraw
            .signals
            .attacks_targeting(&drifted_node)
            .is_empty()
    );
    assert_eq!(after_withdraw.signals.drifted_count(), 0);

    // Forget the supporting source: erasure barrier advances, invalidates prior
    // custody, and removes the forgotten source and its pruned hard-core claim.
    let base_for_forget = workspace.current_revision().expect("base for forget");
    mneme_retention::Engine::new(&mut workspace)
        .execute(mneme_retention::Request {
            actor: "ui-test".to_owned(),
            scope: fixture.scope.clone(),
            base_revision: base_for_forget,
            idempotency_key: "forget-hard-core-source".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(fixture.source_id),
            effective: None,
            policy,
        })
        .expect("forget supporting source");

    let forget_refusal =
        recheck(&fixture.reader, after_withdraw.custody()).expect_err("erasure refuses view");
    assert!(crate::notes::catalog::withholds_index(&forget_refusal));

    let after_forget = explore(&fixture.reader, &Request::default()).expect("post-forget explore");
    let hard_core_node = node_id(fixture.hard_core_id);
    assert!(after_forget.signals.debt_for(&hard_core_node).is_none());
    assert_eq!(after_forget.signals.spof_hard_core_count(), 0);
}
