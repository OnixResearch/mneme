//! End-to-end CLI integration tests for Wave 18 `#75` (Spaced-Repetition Retrievability)
//! and `#106` (VADAOrchestra neuro-symbolic workflow planning):
//! - `mneme memory retrievability` (opt-in default-off, recency/fsrs/rwkv, `--compare --fixture`,
//!   and strict retention-suppression invariance)
//! - `mneme memory orchestra` (dependency ordering, provenance witnesses, regime-drift blocking,
//!   budget exhaustion, cyclic fail-closed, and strict read-only non-mutation)
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]

type TestResult = Result<(), Box<dyn std::error::Error>>;

const FIXED_CLOCK_NANOS: i64 = 1_000_000_000;
const PPM_SCALE: u64 = 1_000_000;
const EXPECTED_FIXTURE_SEQUENCES: u64 = 5;
const EXPECTED_FIXTURE_TRANSITIONS: u64 = 23;
const EXPECTED_AFTER_SUPPRESSION_SEQUENCES: u64 = 4;
const BYTE_SRC_KEEP: u8 = 0x11;
const BYTE_SRC_KEEP_REV: u8 = 0x12;
const BYTE_SRC_FORGET: u8 = 0x21;
const BYTE_SRC_FORGET_REV: u8 = 0x22;
const BYTE_FIXTURE_3: u8 = 0x31;
const BYTE_FIXTURE_4: u8 = 0x41;
const BYTE_FIXTURE_5: u8 = 0x51;
const BYTE_ENTITY_A: u8 = 0x61;
const BYTE_ENTITY_A_REV: u8 = 0x62;
const BYTE_ENTITY_B: u8 = 0x63;
const BYTE_ENTITY_B_REV: u8 = 0x64;
const BYTE_REL: u8 = 0x65;
const BYTE_REL_REV: u8 = 0x66;
const BYTE_SRC_ORCH: u8 = 0x67;
const BYTE_SRC_ORCH_REV: u8 = 0x68;
const BYTE_EV_ACCEPTED: u8 = 0x69;
const BYTE_EV_ACCEPTED_REV: u8 = 0x6A;
const BYTE_EV_PROPOSED: u8 = 0x6B;
const BYTE_EV_PROPOSED_REV: u8 = 0x6C;
const BYTE_CLAIM_ACCEPTED: u8 = 0x6D;
const BYTE_CLAIM_ACCEPTED_REV1: u8 = 0x6E;
const BYTE_CLAIM_ACCEPTED_REV2: u8 = 0x6F;
const BYTE_CLAIM_PROPOSED: u8 = 0x70;
const BYTE_CLAIM_PROPOSED_REV: u8 = 0x71;
const BYTE_DECISION: u8 = 0x72;
const BYTE_DECISION_REV: u8 = 0x73;
const VAULT_SIZE_CURRENT: i64 = 250;
const VAULT_SIZE_DRIFTED: i64 = 5_000;
const VAULT_SIZE_LIMIT: i64 = 1_000;
const STEP_COST_UNIT: u64 = 40;
const STEP_REMAINING_COST: u64 = 20;
const STEP_BUDGET_TWO_COST: u64 = 80;
const STEP_ADMITTED_TWO: u64 = 2;

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_owned())
}

fn run_mneme(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn succeed_json(args: &[&str]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let output = run_mneme(args)?;
    assert!(
        output.status.success(),
        "mneme {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn path_str(path: &std::path::Path) -> Result<&str, Box<dyn std::error::Error>> {
    path.to_str()
        .ok_or_else(|| invalid("non-UTF-8 test path").into())
}

fn init_ws(root: &std::path::Path) -> Result<mneme_store::Workspace, Box<dyn std::error::Error>> {
    Ok(mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(FIXED_CLOCK_NANOS),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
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
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn relation_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::Local {
                    target: from,
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::Local {
                    target: to,
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn build_fixture_json() -> serde_json::Value {
    serde_json::json!([
        {
            "record_id": rid(BYTE_SRC_KEEP).to_hex(),
            "elapsed_since_last_hours": 48,
            "events": [
                { "elapsed_hours": 0, "rating": "good" },
                { "elapsed_hours": 24, "rating": "good" },
                { "elapsed_hours": 72, "rating": "easy" },
                { "elapsed_hours": 192, "rating": "good" },
                { "elapsed_hours": 400, "rating": "good" },
                { "elapsed_hours": 720, "rating": "easy" }
            ]
        },
        {
            "record_id": rid(BYTE_SRC_FORGET).to_hex(),
            "elapsed_since_last_hours": 48,
            "events": [
                { "elapsed_hours": 0, "rating": "easy" },
                { "elapsed_hours": 48, "rating": "good" },
                { "elapsed_hours": 144, "rating": "good" },
                { "elapsed_hours": 336, "rating": "good" },
                { "elapsed_hours": 600, "rating": "good" }
            ]
        },
        {
            "record_id": rid(BYTE_FIXTURE_3).to_hex(),
            "elapsed_since_last_hours": 48,
            "events": [
                { "elapsed_hours": 0, "rating": "again" },
                { "elapsed_hours": 24, "rating": "again" },
                { "elapsed_hours": 18, "rating": "hard" },
                { "elapsed_hours": 72, "rating": "again" },
                { "elapsed_hours": 12, "rating": "good" },
                { "elapsed_hours": 96, "rating": "again" }
            ]
        },
        {
            "record_id": rid(BYTE_FIXTURE_4).to_hex(),
            "elapsed_since_last_hours": 48,
            "events": [
                { "elapsed_hours": 0, "rating": "hard" },
                { "elapsed_hours": 48, "rating": "good" },
                { "elapsed_hours": 500, "rating": "again" },
                { "elapsed_hours": 12, "rating": "good" },
                { "elapsed_hours": 36, "rating": "good" },
                { "elapsed_hours": 96, "rating": "good" }
            ]
        },
        {
            "record_id": rid(BYTE_FIXTURE_5).to_hex(),
            "elapsed_since_last_hours": 48,
            "events": [
                { "elapsed_hours": 0, "rating": "hard" },
                { "elapsed_hours": 96, "rating": "again" },
                { "elapsed_hours": 48, "rating": "again" },
                { "elapsed_hours": 12, "rating": "hard" },
                { "elapsed_hours": 120, "rating": "again" }
            ]
        }
    ])
}

fn seed_orchestra_workspace(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    vault_size: i64,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut ws = init_ws(root)?;
    let base = ws.current_revision()?;

    let entity_a = rid(BYTE_ENTITY_A);
    let entity_b = rid(BYTE_ENTITY_B);
    let rel_id = rid(BYTE_REL);
    let src_id = rid(BYTE_SRC_ORCH);
    let src_rev = rev(BYTE_SRC_ORCH_REV);
    let ev_accepted_id = rid(BYTE_EV_ACCEPTED);
    let ev_proposed_id = rid(BYTE_EV_PROPOSED);
    let claim_accepted_id = rid(BYTE_CLAIM_ACCEPTED);
    let claim_proposed_id = rid(BYTE_CLAIM_PROPOSED);
    let decision_id = rid(BYTE_DECISION);

    let (source_draft, source_blob) = mneme_memory::build_source(
        src_id,
        src_rev,
        scope,
        mneme_memory::SourceOptions {
            bytes: b"Vault metrics telemetry snapshot.",
            media_type: "text/plain; charset=utf-8",
            entity: Some(entity_a),
            path_hint: Some("metrics.txt"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;

    let ev_accepted = mneme_memory::build_evidence(
        ev_accepted_id,
        rev(BYTE_EV_ACCEPTED_REV),
        scope,
        mneme_memory::EvidenceOptions {
            assertion: claim_accepted_id,
            source: src_id,
            source_revision: src_rev,
            span: None,
            anchor: Some("vault-size"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let ev_proposed = mneme_memory::build_evidence(
        ev_proposed_id,
        rev(BYTE_EV_PROPOSED_REV),
        scope,
        mneme_memory::EvidenceOptions {
            assertion: claim_proposed_id,
            source: src_id,
            source_revision: src_rev,
            span: None,
            anchor: Some("candidate"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::ModelExtraction,
            ancestry: &[],
        },
    );

    let accepted_claim_proposed = mneme_memory::build_proposed_assertion(
        claim_accepted_id,
        rev(BYTE_CLAIM_ACCEPTED_REV1),
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_a,
            predicate: "vault_size",
            value: mneme_core::Value::integer(vault_size),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "test-author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                ev_accepted_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let proposed_claim = mneme_memory::build_proposed_assertion(
        claim_proposed_id,
        rev(BYTE_CLAIM_PROPOSED_REV),
        scope,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_b,
            predicate: "pending_signal",
            value: mneme_core::Value::string("unverified"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::ModelExtraction,
            asserted_by: "test-author",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                ev_proposed_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );

    let first_rev = ws
        .commit(mneme_store::CommitCommand {
            base,
            actor: "test-author".to_owned(),
            scope: scope.clone(),
            idempotency_key: "seed-orchestra".to_owned(),
            records: vec![
                entity_draft(
                    entity_a,
                    rev(BYTE_ENTITY_A_REV),
                    scope,
                    "service",
                    "Service A",
                ),
                entity_draft(
                    entity_b,
                    rev(BYTE_ENTITY_B_REV),
                    scope,
                    "service",
                    "Service B",
                ),
                relation_draft(
                    rel_id,
                    rev(BYTE_REL_REV),
                    scope,
                    "supports",
                    entity_a,
                    entity_b,
                ),
                source_draft,
                ev_accepted,
                ev_proposed,
                accepted_claim_proposed,
                proposed_claim,
            ],
            source_blobs: vec![source_blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })?
        .revision;

    let current_claim = ws
        .record_revisions(claim_accepted_id)?
        .into_iter()
        .last()
        .ok_or_else(|| invalid("missing committed claim revision"))?;
    let decision = mneme_memory::build_decision(
        decision_id,
        rev(BYTE_DECISION_REV),
        scope,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: claim_accepted_id,
            actor: "test-author",
            policy: "orchestra-policy/v1",
            input_revision: first_rev,
            outcome: "accepted",
            rationale: "direct support",
            evidence: &[],
            related: &[],
        },
    );
    let accepted_claim_rev = mneme_memory::build_assertion_revision(
        &current_claim,
        rev(BYTE_CLAIM_ACCEPTED_REV2),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    let final_rev = ws
        .commit(mneme_store::CommitCommand {
            base: first_rev,
            actor: "test-author".to_owned(),
            scope: scope.clone(),
            idempotency_key: "accept-vault-size".to_owned(),
            records: vec![decision, accepted_claim_rev],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })?
        .revision;
    Ok(final_rev.to_hex())
}

#[test]
fn retrievability_opt_in_default_off_and_models_read_only() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-retrievability");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "srs").map_err(invalid)?;
    let mut ws = init_ws(&root)?;
    let base = ws.current_revision()?;

    let (src_keep, blob_keep) = mneme_memory::build_source(
        rid(BYTE_SRC_KEEP),
        rev(BYTE_SRC_KEEP_REV),
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Fixed-point retrievability scheduling reference note.",
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("keep.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;

    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-author".to_owned(),
        scope,
        idempotency_key: "seed-srs-optin".to_owned(),
        records: vec![src_keep],
        source_blobs: vec![blob_keep],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;
    let revision_before = ws.current_revision()?.to_hex();
    drop(ws);

    // Default (omitted `--mode`) is opt-in disabled and emits zero hints.
    let disabled = succeed_json(&[
        "memory",
        "retrievability",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:srs",
        "--json",
    ])?;
    assert_eq!(disabled["schema"], "mneme.memory-retrievability.v1");
    assert_eq!(disabled["readOnly"], true);
    assert_eq!(disabled["advisoryOnly"], true);
    assert_eq!(disabled["optIn"], true);
    assert_eq!(disabled["enabled"], false);
    assert_eq!(disabled["mode"], "disabled");
    assert_eq!(disabled["revision"], revision_before);
    let disabled_hints = disabled["hints"]
        .as_array()
        .ok_or_else(|| invalid("missing hints array"))?;
    assert!(disabled_hints.is_empty());

    // Opt-in modes `recency`, `fsrs`, `rwkv` return deterministic fixed-point hints.
    for mode in ["recency", "fsrs", "rwkv"] {
        let first = succeed_json(&[
            "memory",
            "retrievability",
            "--workspace",
            path_str(&root)?,
            "--scope",
            "project:srs",
            "--mode",
            mode,
            "--elapsed-hours",
            "72",
            "--json",
        ])?;
        let second = succeed_json(&[
            "memory",
            "retrievability",
            "--workspace",
            path_str(&root)?,
            "--scope",
            "project:srs",
            "--mode",
            mode,
            "--elapsed-hours",
            "72",
            "--json",
        ])?;
        assert_eq!(first, second);
        assert_eq!(first["enabled"], true);
        assert_eq!(first["mode"], mode);
        let hints = first["hints"]
            .as_array()
            .ok_or_else(|| invalid("missing hints array"))?;
        assert_eq!(hints.len(), 1);
        let hint = hints.first().ok_or_else(|| invalid("expected one hint"))?;
        assert_eq!(hint["recordId"], rid(BYTE_SRC_KEEP).to_hex());
        assert_eq!(hint["model"], mode);
        assert_eq!(hint["advisory"], "read-only-advisory");
        let r_ppm = hint["retrievabilityPpm"]
            .as_u64()
            .ok_or_else(|| invalid("missing retrievabilityPpm"))?;
        let u_ppm = hint["reviewUrgencyPpm"]
            .as_u64()
            .ok_or_else(|| invalid("missing reviewUrgencyPpm"))?;
        let interval = hint["nextIntervalHours"]
            .as_u64()
            .ok_or_else(|| invalid("missing nextIntervalHours"))?;
        assert_eq!(r_ppm.saturating_add(u_ppm), PPM_SCALE);
        assert!(interval >= 1);
    }

    // Strictly read-only: revision unchanged.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}

#[test]
fn retrievability_compare_fixture_and_retention_suppression_invariance() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-srs-suppression");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "srs").map_err(invalid)?;
    let mut ws = init_ws(&root)?;
    let base = ws.current_revision()?;

    let (src_keep, blob_keep) = mneme_memory::build_source(
        rid(BYTE_SRC_KEEP),
        rev(BYTE_SRC_KEEP_REV),
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Retained memory item.",
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("keep.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;
    let (src_forget, blob_forget) = mneme_memory::build_source(
        rid(BYTE_SRC_FORGET),
        rev(BYTE_SRC_FORGET_REV),
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"Sensitive memory item to forget.",
            media_type: "text/plain; charset=utf-8",
            entity: None,
            path_hint: Some("forget.md"),
        },
    )
    .map_err(|error| invalid(&error.to_string()))?;

    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "test-author".to_owned(),
        scope: scope.clone(),
        idempotency_key: "seed-srs-suppress".to_owned(),
        records: vec![src_keep, src_forget],
        source_blobs: vec![blob_keep, blob_forget],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    let fixture_path = dir.path().join("review-fixture.json");
    std::fs::write(&fixture_path, build_fixture_json().to_string())?;

    // Before forgetting: all 5 fixture sequences are evaluated and adaptive models beat recency.
    let before = succeed_json(&[
        "memory",
        "retrievability",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:srs",
        "--mode",
        "rwkv",
        "--compare",
        "--fixture",
        path_str(&fixture_path)?,
        "--json",
    ])?;
    assert_eq!(
        before["comparison"]["sequenceCount"],
        EXPECTED_FIXTURE_SEQUENCES
    );
    assert_eq!(
        before["comparison"]["evaluatedTransitions"],
        EXPECTED_FIXTURE_TRANSITIONS
    );
    let recency_brier = before["comparison"]["recency"]["brierScorePpm"]
        .as_u64()
        .ok_or_else(|| invalid("missing recency brierScorePpm"))?;
    let fsrs_brier = before["comparison"]["fsrs"]["brierScorePpm"]
        .as_u64()
        .ok_or_else(|| invalid("missing fsrs brierScorePpm"))?;
    let rwkv_brier = before["comparison"]["rwkv"]["brierScorePpm"]
        .as_u64()
        .ok_or_else(|| invalid("missing rwkv brierScorePpm"))?;
    assert!(rwkv_brier < recency_brier);
    assert!(fsrs_brier < recency_brier);
    assert_ne!(before["comparison"]["bestBrierModel"], "recency");
    assert_eq!(before["recordsSuppressed"], 0);
    let before_hints = before["hints"]
        .as_array()
        .ok_or_else(|| invalid("missing hints"))?;
    assert!(
        before_hints
            .iter()
            .any(|hint| hint["recordId"] == rid(BYTE_SRC_FORGET).to_hex())
    );

    // Execute real retention forget barrier on `BYTE_SRC_FORGET`.
    let current_rev = ws.current_revision()?;
    let mut retention = mneme_retention::Engine::new(&mut ws);
    retention.execute(mneme_retention::Request {
        actor: "test-operator".to_owned(),
        scope: scope.clone(),
        base_revision: current_rev,
        idempotency_key: "forget-sensitive-item".to_owned(),
        operation: mneme_retention::OperationKind::Forget,
        selector: mneme_retention::Selector::Source(rid(BYTE_SRC_FORGET)),
        effective: None,
        policy: mneme_retention::Policy::default(),
    })?;
    let rev_after_forget = ws.current_revision()?.to_hex();
    drop(ws);

    // After forgetting: suppressed record MUST NOT emit any hint in fixture OR workspace mode.
    let after_fixture = succeed_json(&[
        "memory",
        "retrievability",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:srs",
        "--mode",
        "rwkv",
        "--compare",
        "--fixture",
        path_str(&fixture_path)?,
        "--json",
    ])?;
    assert_eq!(after_fixture["recordsSuppressed"], 1);
    assert_eq!(
        after_fixture["comparison"]["sequenceCount"],
        EXPECTED_AFTER_SUPPRESSION_SEQUENCES
    );
    let after_hints = after_fixture["hints"]
        .as_array()
        .ok_or_else(|| invalid("missing hints"))?;
    assert!(
        !after_hints
            .iter()
            .any(|hint| hint["recordId"] == rid(BYTE_SRC_FORGET).to_hex())
    );
    assert!(
        after_hints
            .iter()
            .any(|hint| hint["recordId"] == rid(BYTE_SRC_KEEP).to_hex())
    );

    let after_ws = succeed_json(&[
        "memory",
        "retrievability",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:srs",
        "--mode",
        "fsrs",
        "--elapsed-hours",
        "48",
        "--json",
    ])?;
    assert_eq!(after_ws["recordsSuppressed"], 1);
    let ws_hints = after_ws["hints"]
        .as_array()
        .ok_or_else(|| invalid("missing hints"))?;
    assert_eq!(ws_hints.len(), 1);
    assert_eq!(ws_hints[0]["recordId"], rid(BYTE_SRC_KEEP).to_hex());

    // Fail-closed: `--compare` without `--fixture` exits non-zero.
    let missing_fixture = run_mneme(&[
        "memory",
        "retrievability",
        "--workspace",
        path_str(&root)?,
        "--compare",
    ])?;
    assert!(!missing_fixture.status.success());

    // Strictly read-only: revision remained at `rev_after_forget`.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], rev_after_forget);
    Ok(())
}

#[test]
fn orchestra_dependency_ordering_provenance_and_read_only() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-orchestra-ok");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "orch").map_err(invalid)?;
    let revision_before = seed_orchestra_workspace(&root, &scope, VAULT_SIZE_CURRENT)?;

    let spec_path = dir.path().join("workflow.json");
    std::fs::write(
        &spec_path,
        serde_json::json!({
            "id": "wf-e2e",
            "version": "1.0",
            "steps": [
                {
                    "id": "publish",
                    "label": "Publish report",
                    "priority": 10,
                    "voi_ppm": 900_000,
                    "cost_units": 15,
                    "guards": [
                        { "kind": "depends-on-step", "step_id": "verify" }
                    ]
                },
                {
                    "id": "verify",
                    "label": "Verify telemetry and claim",
                    "priority": 20,
                    "voi_ppm": 950_000,
                    "cost_units": 10,
                    "guards": [
                        {
                            "kind": "requires-predicate",
                            "predicate": "relation",
                            "terms": [
                                { "kind": "symbol", "value": "supports" },
                                null,
                                null
                            ],
                            "min_epistemic": "accepted"
                        },
                        {
                            "kind": "requires-current-regime",
                            "envelope": {
                                "predicates": [
                                    {
                                        "fact_key": "vault_size",
                                        "op": "lte",
                                        "expected": {
                                            "kind": "single",
                                            "value": { "kind": "integer", "value": VAULT_SIZE_LIMIT }
                                        }
                                    }
                                ]
                            }
                        },
                        {
                            "kind": "requires-accepted-claim",
                            "claim_id": rid(BYTE_CLAIM_ACCEPTED).to_hex()
                        }
                    ]
                },
                {
                    "id": "unaccepted_guard",
                    "label": "Must not auto-promote proposed claim",
                    "priority": 5,
                    "voi_ppm": 900_000,
                    "cost_units": 5,
                    "guards": [
                        {
                            "kind": "requires-accepted-claim",
                            "claim_id": rid(BYTE_CLAIM_PROPOSED).to_hex()
                        }
                    ]
                }
            ]
        })
        .to_string(),
    )?;

    let plan_a = succeed_json(&[
        "memory",
        "orchestra",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:orch",
        "--spec",
        path_str(&spec_path)?,
        "--json",
    ])?;
    let plan_b = succeed_json(&[
        "memory",
        "orchestra",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:orch",
        "--spec",
        path_str(&spec_path)?,
        "--json",
    ])?;
    assert_eq!(plan_a, plan_b);
    assert_eq!(plan_a["schema"], "mneme.memory-orchestra.v1");
    assert_eq!(plan_a["readOnly"], true);
    assert_eq!(plan_a["proposedOnly"], true);
    assert_eq!(plan_a["status"], "proposed");
    assert_eq!(plan_a["revision"], revision_before);
    assert_eq!(
        plan_a["executionOrder"],
        serde_json::json!(["verify", "publish"])
    );
    assert_eq!(plan_a["admittedCount"], STEP_ADMITTED_TWO);

    let witnesses = plan_a["witnessRecords"]
        .as_array()
        .ok_or_else(|| invalid("missing witnessRecords"))?;
    assert!(witnesses.iter().any(|w| w == &rid(BYTE_REL).to_hex()));
    assert!(
        witnesses
            .iter()
            .any(|w| w == &rid(BYTE_CLAIM_ACCEPTED).to_hex())
    );

    let steps = plan_a["steps"]
        .as_array()
        .ok_or_else(|| invalid("missing steps"))?;
    let unaccepted = steps
        .iter()
        .find(|step| step["stepId"] == "unaccepted_guard")
        .ok_or_else(|| invalid("missing unaccepted_guard step"))?;
    assert_eq!(unaccepted["epistemic"], "proposed");
    assert_eq!(
        unaccepted["decision"]["kind"],
        "blocked-by-unsatisfied-guard"
    );

    // Strictly read-only: workspace revision unchanged.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}

#[test]
fn orchestra_regime_drift_blocking_and_cycle_rejection() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-orchestra-drift");
    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "drift").map_err(invalid)?;
    let revision_before = seed_orchestra_workspace(&root, &scope, VAULT_SIZE_DRIFTED)?;

    let spec_path = dir.path().join("drift-workflow.json");
    std::fs::write(
        &spec_path,
        serde_json::json!({
            "id": "wf-drift",
            "version": "1.0",
            "steps": [
                {
                    "id": "verify",
                    "label": "Verify under regime limit",
                    "priority": 10,
                    "voi_ppm": 900_000,
                    "cost_units": 10,
                    "guards": [
                        {
                            "kind": "requires-current-regime",
                            "envelope": {
                                "predicates": [
                                    {
                                        "fact_key": "vault_size",
                                        "op": "lte",
                                        "expected": {
                                            "kind": "single",
                                            "value": { "kind": "integer", "value": VAULT_SIZE_LIMIT }
                                        }
                                    }
                                ]
                            }
                        }
                    ]
                },
                {
                    "id": "publish",
                    "label": "Publish after verify",
                    "priority": 5,
                    "voi_ppm": 900_000,
                    "cost_units": 10,
                    "guards": [
                        { "kind": "depends-on-step", "step_id": "verify" }
                    ]
                }
            ]
        })
        .to_string(),
    )?;

    let plan = succeed_json(&[
        "memory",
        "orchestra",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:drift",
        "--spec",
        path_str(&spec_path)?,
        "--json",
    ])?;
    assert_eq!(plan["status"], "proposed");
    let order = plan["executionOrder"]
        .as_array()
        .ok_or_else(|| invalid("missing executionOrder"))?;
    assert!(order.is_empty());

    let steps = plan["steps"]
        .as_array()
        .ok_or_else(|| invalid("missing steps"))?;
    let verify_step = steps
        .iter()
        .find(|step| step["stepId"] == "verify")
        .ok_or_else(|| invalid("missing verify step"))?;
    assert_eq!(verify_step["decision"]["kind"], "blocked-by-regime-drift");
    assert_eq!(
        verify_step["decision"]["regimeStatus"]["status"],
        "regime_drifted"
    );

    let publish_step = steps
        .iter()
        .find(|step| step["stepId"] == "publish")
        .ok_or_else(|| invalid("missing publish step"))?;
    assert_eq!(publish_step["decision"]["kind"], "deferred");

    // Cyclic workflow fails closed with non-zero exit code.
    let cycle_spec = dir.path().join("cycle-workflow.json");
    std::fs::write(
        &cycle_spec,
        serde_json::json!({
            "id": "wf-cycle",
            "version": "1.0",
            "steps": [
                {
                    "id": "a",
                    "guards": [{ "kind": "depends-on-step", "step_id": "b" }]
                },
                {
                    "id": "b",
                    "guards": [{ "kind": "depends-on-step", "step_id": "a" }]
                }
            ]
        })
        .to_string(),
    )?;
    let cycle_out = run_mneme(&[
        "memory",
        "orchestra",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:drift",
        "--spec",
        path_str(&cycle_spec)?,
    ])?;
    assert!(!cycle_out.status.success());

    // Strictly read-only: revision unchanged.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}

#[test]
fn orchestra_budget_exhaustion_max_steps_and_max_cost() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws-orchestra-budget");
    let ws = init_ws(&root)?;
    let revision_before = ws.current_revision()?.to_hex();
    drop(ws);

    let spec_path = dir.path().join("budget-workflow.json");
    std::fs::write(
        &spec_path,
        serde_json::json!({
            "id": "wf-budget",
            "version": "1.0",
            "steps": [
                {
                    "id": "step_low",
                    "label": "Low priority",
                    "priority": 10,
                    "voi_ppm": 800_000,
                    "cost_units": STEP_COST_UNIT,
                    "guards": []
                },
                {
                    "id": "step_high",
                    "label": "High priority",
                    "priority": 30,
                    "voi_ppm": 900_000,
                    "cost_units": STEP_COST_UNIT,
                    "guards": []
                },
                {
                    "id": "step_mid",
                    "label": "Mid priority",
                    "priority": 20,
                    "voi_ppm": 850_000,
                    "cost_units": STEP_COST_UNIT,
                    "guards": []
                }
            ]
        })
        .to_string(),
    )?;

    // Tight cost budget (`--max-cost 60`): admits only `step_high` (40), exhausts `step_mid` and `step_low`.
    let cost_capped = succeed_json(&[
        "memory",
        "orchestra",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:budget",
        "--spec",
        path_str(&spec_path)?,
        "--max-cost",
        "60",
        "--json",
    ])?;
    assert_eq!(
        cost_capped["executionOrder"],
        serde_json::json!(["step_high"])
    );
    assert_eq!(cost_capped["admittedCount"], 1);
    assert_eq!(cost_capped["totalCostUnits"], STEP_COST_UNIT);
    let cost_steps = cost_capped["steps"]
        .as_array()
        .ok_or_else(|| invalid("missing steps"))?;
    let mid_step = cost_steps
        .iter()
        .find(|step| step["stepId"] == "step_mid")
        .ok_or_else(|| invalid("missing step_mid"))?;
    assert_eq!(mid_step["decision"]["kind"], "budget-exhausted");
    assert_eq!(mid_step["decision"]["requiredCostUnits"], STEP_COST_UNIT);
    assert_eq!(
        mid_step["decision"]["remainingCostUnits"],
        STEP_REMAINING_COST
    );

    // Step cap (`--max-steps 2 --max-cost 200`): admits `step_high` and `step_mid`, exhausts `step_low`.
    let step_capped = succeed_json(&[
        "memory",
        "orchestra",
        "--workspace",
        path_str(&root)?,
        "--scope",
        "project:budget",
        "--spec",
        path_str(&spec_path)?,
        "--max-steps",
        "2",
        "--max-cost",
        "200",
        "--json",
    ])?;
    assert_eq!(
        step_capped["executionOrder"],
        serde_json::json!(["step_high", "step_mid"])
    );
    assert_eq!(step_capped["admittedCount"], STEP_ADMITTED_TWO);
    assert_eq!(step_capped["totalCostUnits"], STEP_BUDGET_TWO_COST);
    let step_cap_entries = step_capped["steps"]
        .as_array()
        .ok_or_else(|| invalid("missing steps"))?;
    let low_step = step_cap_entries
        .iter()
        .find(|step| step["stepId"] == "step_low")
        .ok_or_else(|| invalid("missing step_low"))?;
    assert_eq!(low_step["decision"]["kind"], "budget-exhausted");

    // Strictly read-only: revision unchanged.
    let status = succeed_json(&["workspace", "status", path_str(&root)?])?;
    assert_eq!(status["revision"], revision_before);
    Ok(())
}
