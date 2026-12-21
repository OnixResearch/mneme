//! Deterministic frozen changing-evidence precision evaluation and non-promotion
//! invariant tests for the opt-in space-attached curator (`OnixResearch/mneme#71`).

#![allow(clippy::expect_used)]

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
}

fn id(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn init_vault(root: &std::path::Path) {
    let root_str = root.to_str().expect("utf8 root");
    let init = run_mneme(&["workspace", "init", root_str]).expect("init");
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
}

fn import_note(root: &std::path::Path, rel_path: &str, body: &str, scope: &str, key: &str) {
    let full = root.join("working").join(rel_path);
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).expect("mkdir");
    }
    std::fs::write(&full, body).expect("write note");
    let root_str = root.to_str().expect("utf8 root");
    let out = run_mneme(&[
        "document",
        "import",
        root_str,
        rel_path,
        "--scope",
        scope,
        "--actor",
        "local-operator",
        "--idempotency-key",
        key,
    ])
    .expect("import");
    assert!(
        out.status.success(),
        "import {rel_path} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    entity_type: &str,
    label: &str,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(entity_type),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::symbol_dictionary([]),
            ),
        ]),
    }
}

fn source_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    entity: mneme_core::RecordId,
    path_hint: &str,
    bytes: &[u8],
) -> (mneme_store::RecordDraft, mneme_store::SourceBlobDraft) {
    mneme_memory::build_source(
        record_id,
        revision_id,
        scope,
        mneme_memory::SourceOptions {
            bytes,
            media_type: "text/plain",
            entity: Some(entity),
            path_hint: Some(path_hint),
        },
    )
    .expect("build source")
}

#[test]
fn curator_is_default_off_and_refuses_without_opt_in() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");
    init_vault(root);

    let before_rev = {
        let ws =
            mneme_store::Workspace::open_read_only(root, mneme_store::WorkspaceConfig::default())
                .expect("open");
        ws.current_revision().expect("rev")
    };

    let refused = run_mneme(&["miner", "curate", root_str, "--scope", "workspace:eval"])
        .expect("run curate without opt-in");
    assert!(
        !refused.status.success(),
        "curator must fail closed when --enable-curator is omitted"
    );
    let err_text = String::from_utf8_lossy(&refused.stderr);
    assert!(
        err_text.contains("disabled by default"),
        "expected default-off error, got: {err_text}"
    );

    let after_rev = {
        let ws =
            mneme_store::Workspace::open_read_only(root, mneme_store::WorkspaceConfig::default())
                .expect("open");
        ws.current_revision().expect("rev")
    };
    assert_eq!(
        before_rev, after_rev,
        "refused curator must not mutate vault"
    );
}

#[test]
fn curator_frozen_changing_evidence_precision_and_non_promotion_eval() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");
    init_vault(root);

    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "eval").expect("scope");

    // 1. Seed canonical entities + one human-Accepted belief + one conflicting active assertion.
    let subject_proto = id(0x11);
    let src_accepted = id(0x21);
    let src_conflict = id(0x22);
    let ev_accepted = id(0x31);
    let ev_conflict = id(0x32);
    let assertion_accepted = id(0x41);
    let assertion_conflict = id(0x42);
    let human_decision = id(0x51);
    let entity_distractor_a = id(0x61);
    let entity_distractor_b = id(0x62);
    let entity_spec_v1 = id(0x71);
    let entity_spec_v2 = id(0x72);
    let entity_audit = id(0x73);

    {
        let mut ws = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())
            .expect("open ws");
        let base = ws.current_revision().expect("rev");
        let (src_acc_draft, blob_acc) = source_draft(
            src_accepted,
            rev(0x21),
            &scope,
            subject_proto,
            "latency-nominal.txt",
            b"Protocol V1 latency_target is 10ms under nominal load.",
        );
        let (src_con_draft, blob_con) = source_draft(
            src_conflict,
            rev(0x22),
            &scope,
            subject_proto,
            "latency-stale.txt",
            b"Stale benchmark claimed Protocol V1 latency_target is 250ms.",
        );
        let ev_acc_draft = mneme_memory::build_evidence(
            ev_accepted,
            rev(0x31),
            &scope,
            mneme_memory::EvidenceOptions {
                assertion: assertion_accepted,
                source: src_accepted,
                source_revision: rev(0x21),
                span: Some(mneme_core::SourceSpan::new(0, 53).expect("span")),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let ev_con_draft = mneme_memory::build_evidence(
            ev_conflict,
            rev(0x32),
            &scope,
            mneme_memory::EvidenceOptions {
                assertion: assertion_conflict,
                source: src_conflict,
                source_revision: rev(0x22),
                span: Some(mneme_core::SourceSpan::new(0, 58).expect("span")),
                anchor: None,
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        );
        let ts = mneme_core::Timestamp::parse("2026-11-20T00:00:00Z").expect("ts");
        let a_acc_proposed = mneme_memory::build_proposed_assertion(
            assertion_accepted,
            rev(0x41),
            &scope,
            mneme_memory::ProposedAssertionOptions {
                subject: subject_proto,
                predicate: "latency_target",
                value: mneme_core::Value::string("10ms"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "human-architect",
                valid_time: mneme_core::ValidTime::Bounded {
                    start: Some(ts),
                    end: None,
                },
                evidence: &[mneme_core::Reference::local(
                    ev_accepted,
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        let a_con_proposed = mneme_memory::build_proposed_assertion(
            assertion_conflict,
            rev(0x42),
            &scope,
            mneme_memory::ProposedAssertionOptions {
                subject: subject_proto,
                predicate: "latency_target",
                value: mneme_core::Value::string("250ms"),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::AuthoredStatement,
                asserted_by: "legacy-importer",
                valid_time: mneme_core::ValidTime::Bounded {
                    start: Some(ts),
                    end: None,
                },
                evidence: &[mneme_core::Reference::local(
                    ev_conflict,
                    mneme_core::RecordKind::Evidence,
                )],
                extraction: None,
                superseded_by: None,
            },
        );
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "human-architect".to_owned(),
            scope: scope.clone(),
            idempotency_key: "seed-frozen-eval-base".to_owned(),
            records: vec![
                entity_draft(
                    subject_proto,
                    rev(0x11),
                    &scope,
                    "protocol",
                    "Protocol V1 Target",
                ),
                entity_draft(entity_spec_v1, rev(0x71), &scope, "note", "Protocol V1"),
                entity_draft(entity_spec_v2, rev(0x72), &scope, "note", "Protocol V2"),
                entity_draft(entity_audit, rev(0x73), &scope, "note", "Contention Audit"),
                entity_draft(
                    entity_distractor_a,
                    rev(0x61),
                    &scope,
                    "note",
                    "Sourdough Recipe",
                ),
                entity_draft(
                    entity_distractor_b,
                    rev(0x62),
                    &scope,
                    "note",
                    "Tomato Pruning",
                ),
                src_acc_draft,
                src_con_draft,
                ev_acc_draft,
                ev_con_draft,
                a_acc_proposed,
                a_con_proposed,
            ],
            source_blobs: vec![blob_acc, blob_con],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("seed base commit");

        // Explicitly accept `assertion_accepted` via a human Decision so we can verify
        // the curator NEVER touches accepted beliefs or emits Decisions.
        let rev_after_seed = ws.current_revision().expect("rev");
        let acc_env = ws
            .current_record(assertion_accepted)
            .expect("read")
            .expect("present");
        let decision = mneme_memory::build_decision(
            human_decision,
            rev(0x51),
            &scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: assertion_accepted,
                actor: "human-architect",
                policy: "human-review-v1",
                input_revision: rev_after_seed,
                outcome: "accepted",
                rationale: "verified nominal latency target",
                evidence: &[mneme_core::Reference::local(
                    ev_accepted,
                    mneme_core::RecordKind::Evidence,
                )],
                related: &[],
            },
        );
        let accepted_rev = mneme_memory::build_assertion_revision(
            &acc_env,
            rev(0x43),
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(human_decision, mneme_core::RecordKind::Decision),
            None,
        );
        ws.commit(mneme_store::CommitCommand {
            base: rev_after_seed,
            actor: "human-architect".to_owned(),
            scope: scope.clone(),
            idempotency_key: "seed-human-accept".to_owned(),
            records: vec![decision, accepted_rev],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("accept assertion");
    }

    // 2. Import frozen corpus: 3 positive protocol notes + 2 unrelated distractor notes.
    import_note(
        root,
        "spec-v1.adoc",
        &format!(
            "= Protocol V1\n:entity-id: {}\n\nBaseline replicated commit ledger specification with Merkle digests.\n",
            entity_spec_v1.to_hex()
        ),
        "workspace:eval",
        "imp-v1",
    );
    import_note(
        root,
        "spec-v2.adoc",
        &format!(
            "= Protocol V2\n:entity-id: {}\n\nSee xref:spec-v1.adoc[Protocol V1]. This specification extends Protocol V1 with incremental proofs. It also supersedes Protocol V1 for replicated commit ledger Merkle digests.\n",
            entity_spec_v2.to_hex()
        ),
        "workspace:eval",
        "imp-v2",
    );
    import_note(
        root,
        "audit.adoc",
        &format!(
            "= Contention Audit\n:entity-id: {}\n\nUnder saturation, benchmark evidence contradicts Protocol V1 replicated commit ledger assumptions.\n",
            entity_audit.to_hex()
        ),
        "workspace:eval",
        "imp-audit",
    );
    import_note(
        root,
        "cooking.adoc",
        &format!(
            "= Sourdough Recipe\n:entity-id: {}\n\nFerment flour and hydration overnight in a warm kitchen basket.\n",
            entity_distractor_a.to_hex()
        ),
        "workspace:eval",
        "imp-cook",
    );
    import_note(
        root,
        "gardening.adoc",
        &format!(
            "= Tomato Pruning\n:entity-id: {}\n\nTrim lower foliage around backyard trellises after sunrise watering.\n",
            entity_distractor_b.to_hex()
        ),
        "workspace:eval",
        "imp-garden",
    );

    // 3. Phase 1: Run bounded opt-in curator.
    let phase1 = run_mneme(&[
        "miner",
        "curate",
        root_str,
        "--scope",
        "workspace:eval",
        "--enable-curator",
        "--max-proposals",
        "32",
        "--min-cosine",
        "0.10",
        "--at",
        "2026-11-23T00:00:00Z",
    ])
    .expect("phase1 curate");
    assert!(
        phase1.status.success(),
        "phase1 curate failed: {}",
        String::from_utf8_lossy(&phase1.stderr)
    );
    let p1: serde_json::Value = serde_json::from_slice(&phase1.stdout).expect("p1 json");
    assert_eq!(p1["committed"], true);
    assert_eq!(p1["accepted"], false);
    assert_eq!(p1["promotedCount"], 0);
    assert_eq!(p1["staleProposals"].as_array().expect("stale").len(), 0);

    // Verify all 3 proposal categories emitted: contradiction_flag, consolidation, backlink.
    let cats = &p1["proposalsByCategory"];
    assert!(
        cats["contradiction_flag"].as_u64().unwrap_or(0) >= 2,
        "expected >= 2 contradiction flags (structured + textual): {p1}"
    );
    assert!(
        cats["consolidation"].as_u64().unwrap_or(0) >= 2,
        "expected >= 2 consolidation proposals (extends + supersedes): {p1}"
    );
    assert!(
        cats["backlink"].as_u64().unwrap_or(0) >= 2,
        "expected >= 2 backlink proposals (xref + reciprocal backlink_candidate): {p1}"
    );

    // Precision evaluation on frozen ground truth: zero false positives on distractor entities!
    let proposals = p1["proposals"].as_array().expect("proposals");
    assert!(!proposals.is_empty());
    let distractor_a_hex = entity_distractor_a.to_hex();
    let distractor_b_hex = entity_distractor_b.to_hex();
    let mut true_positives = 0_usize;
    let mut false_positives = 0_usize;
    for item in proposals {
        assert_eq!(item["status"], "proposed");
        let text = item.to_string();
        if text.contains(&distractor_a_hex)
            || text.contains(&distractor_b_hex)
            || text.to_ascii_lowercase().contains("sourdough")
            || text.to_ascii_lowercase().contains("tomato")
        {
            false_positives += 1;
        } else {
            true_positives += 1;
        }
    }
    let precision = (true_positives as f64) / ((true_positives + false_positives) as f64);
    assert_eq!(
        false_positives, 0,
        "distractors produced false positives: {p1}"
    );
    assert!(
        precision >= 0.90,
        "frozen precision below threshold: {precision:.3}"
    );

    // Verify hard non-promotion invariant directly against workspace ledger!
    let (decisions_count, accepted_count) = {
        let ws =
            mneme_store::Workspace::open_read_only(root, mneme_store::WorkspaceConfig::default())
                .expect("open ws");
        let snap = ws.snapshot().expect("snap");
        let decisions = snap
            .records
            .iter()
            .filter(|r| r.kind == mneme_core::RecordKind::Decision)
            .count();
        let accepted = snap
            .records
            .iter()
            .filter(|r| {
                r.kind == mneme_core::RecordKind::Assertion
                    && r.payload
                        .get("lifecycle")
                        .and_then(mneme_core::Value::as_symbol)
                        .is_some_and(|s| s.as_str() == "accepted")
            })
            .count();
        for rec in &snap.records {
            if rec.kind == mneme_core::RecordKind::Relation {
                let status = rec
                    .payload
                    .get("properties")
                    .and_then(mneme_core::Value::as_dictionary)
                    .and_then(|d| d.get(&mneme_core::Value::symbol("status")))
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str);
                assert_eq!(status, Some("proposed"));
            }
        }
        (decisions, accepted)
    };
    assert_eq!(
        decisions_count, 1,
        "curator must never emit Decision records"
    );
    assert_eq!(accepted_count, 1, "curator must never promote beliefs");

    // Idempotent replay before evidence changes must commit zero new records.
    let replay = run_mneme(&[
        "miner",
        "curate",
        root_str,
        "--scope",
        "workspace:eval",
        "--enable-curator",
        "--max-proposals",
        "32",
        "--min-cosine",
        "0.10",
        "--at",
        "2026-11-23T00:00:00Z",
    ])
    .expect("replay curate");
    assert!(replay.status.success());
    let rep_json: serde_json::Value = serde_json::from_slice(&replay.stdout).expect("rep json");
    assert_eq!(rep_json["committed"], false);
    assert_eq!(rep_json["proposalCount"], 0);

    // 4. Phase 2 (Changing Evidence): withdraw `src_conflict` AND revise `spec-v2.adoc`.
    {
        let mut ws = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())
            .expect("open ws");
        let base_rev = ws.current_revision().expect("rev");
        let mut retention = mneme_retention::Engine::new(&mut ws);
        retention
            .execute(mneme_retention::Request {
                actor: "retention-officer".to_owned(),
                scope: scope.clone(),
                base_revision: base_rev,
                idempotency_key: "withdraw-conflicting-source".to_owned(),
                operation: mneme_retention::OperationKind::AssertionRetraction,
                selector: mneme_retention::Selector::SourceSupport(src_conflict),
                effective: None,
                policy: mneme_retention::Policy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            })
            .expect("withdraw conflicting source");
    }

    // Revise `spec-v2.adoc` to add a new verbatim `supports` statement referencing Protocol V1.
    import_note(
        root,
        "spec-v2.adoc",
        &format!(
            "= Protocol V2\n:entity-id: {}\n\nSee xref:spec-v1.adoc[Protocol V1]. This specification extends Protocol V1 with incremental proofs. It also supersedes Protocol V1 for replicated commit ledger Merkle digests. Independent recovery traces supports Protocol V1 durability invariants.\n",
            entity_spec_v2.to_hex()
        ),
        "workspace:eval",
        "imp-v2-revised",
    );

    let phase2 = run_mneme(&[
        "miner",
        "curate",
        root_str,
        "--scope",
        "workspace:eval",
        "--enable-curator",
        "--max-proposals",
        "32",
        "--min-cosine",
        "0.10",
        "--at",
        "2026-11-24T00:00:00Z",
    ])
    .expect("phase2 curate");
    assert!(
        phase2.status.success(),
        "phase2 curate failed: {}",
        String::from_utf8_lossy(&phase2.stderr)
    );
    let p2: serde_json::Value = serde_json::from_slice(&phase2.stdout).expect("p2 json");
    assert_eq!(p2["accepted"], false);
    assert_eq!(p2["promotedCount"], 0);

    // Retraction & revision handling: staleProposals must flag proposals whose backing source was withdrawn or revised!
    let stale = p2["staleProposals"].as_array().expect("staleProposals");
    assert!(
        !stale.is_empty(),
        "expected staleProposals after withdrawing src_conflict and revising spec-v2.adoc: {p2}"
    );
    let stale_reasons: std::collections::BTreeSet<&str> =
        stale.iter().filter_map(|s| s["reason"].as_str()).collect();
    let has_withdrawn_reason = stale_reasons.contains("ancestor_withdrawn")
        || stale_reasons.contains("evidence_withdrawn");
    assert!(
        has_withdrawn_reason,
        "expected withdrawn evidence detection in staleProposals: {stale:?}"
    );
    assert!(
        stale_reasons.contains("source_revised"),
        "expected revised source detection in staleProposals: {stale:?}"
    );

    // New revised evidence emits a fresh grounded `supports` consolidation proposal, never citing withdrawn source!
    let p2_proposals = p2["proposals"].as_array().expect("p2 proposals");
    let withdrawn_hex = src_conflict.to_hex();
    let has_new_supports = p2_proposals.iter().any(|item| {
        assert_ne!(
            item["sourceRevision"].as_str(),
            Some(withdrawn_hex.as_str()),
            "withdrawn source must never be cited"
        );
        item["category"] == "consolidation" && item["relationType"] == "supports"
    });
    assert!(
        has_new_supports,
        "revised spec-v2.adoc should emit new proposed `supports` consolidation: {p2}"
    );

    // Final non-promotion verification: still exactly 1 human Decision and 1 Accepted belief!
    let ws = mneme_store::Workspace::open_read_only(root, mneme_store::WorkspaceConfig::default())
        .expect("open ws");
    let snap = ws.snapshot().expect("snap");
    assert_eq!(
        snap.records
            .iter()
            .filter(|r| r.kind == mneme_core::RecordKind::Decision)
            .count(),
        1
    );
    assert_eq!(
        snap.records
            .iter()
            .filter(|r| {
                r.kind == mneme_core::RecordKind::Assertion
                    && r.payload
                        .get("lifecycle")
                        .and_then(mneme_core::Value::as_symbol)
                        .is_some_and(|s| s.as_str() == "accepted")
            })
            .count(),
        1
    );
}
