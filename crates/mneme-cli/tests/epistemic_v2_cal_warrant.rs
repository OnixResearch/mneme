//! End-to-end integration tests for Wave 16 Phase 2 Cairns #1, #2, and #8:
//! - `mneme memory lineage` (read-set DAG collapse & `N_eff`)
//! - `mneme memory calibration` (proper-scoring calibration & trust discounting)
//! - `mneme agent audit-warrant` (Conservation of Epistemic Warrant anti-laundering gate)
//! - `mneme_compile_context` (`context_read_set`, `epistemic_posture`, `abstention_note`)
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::{BufRead, Write};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SCOPE_TEXT: &str = "project:epistemic-v2";

fn scope() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "epistemic-v2",
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn open_workspace(path: &std::path::Path) -> TestResult<mneme_store::Workspace> {
    Ok(mneme_store::Workspace::create(
        path,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )?)
}

fn batch(
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> TestResult<mneme_memory::Batch> {
    Ok(mneme_memory::Batch {
        actor: "test-author".to_owned(),
        scope: scope()?,
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications: Vec::new(),
    })
}

fn seed_entity(workspace: &mut mneme_store::Workspace) -> TestResult {
    let entity = mneme_core::fixtures::entity();
    let draft = mneme_store::RecordDraft {
        schema_version: entity.schema_version,
        kind: entity.kind,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: entity.predecessor,
        scope: scope()?,
        payload: entity.payload,
    };
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch("entity", vec![draft], Vec::new())?)?;
    Ok(())
}

fn commit_source(
    workspace: &mut mneme_store::Workspace,
    key: &str,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    text: &[u8],
) -> TestResult {
    let (source, blob) = mneme_memory::build_source(
        source_id,
        source_rev,
        &scope()?,
        mneme_memory::SourceOptions {
            bytes: text,
            media_type: "text/plain",
            entity: Some(mneme_core::fixtures::entity_id()),
            path_hint: Some("note.txt"),
        },
    )?;
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch(key, vec![source], vec![blob])?)?;
    Ok(())
}

struct AssertionSpec<'a> {
    key: &'a str,
    assertion_id: mneme_core::RecordId,
    assertion_rev: mneme_core::RevisionId,
    predicate: &'a str,
    value_text: &'a str,
    asserted_by: &'a str,
    evidence_specs: &'a [(
        mneme_core::RecordId,
        mneme_core::RevisionId,
        mneme_core::RecordId,
        mneme_core::RevisionId,
    )],
}

fn commit_assertion_with_evidence(
    workspace: &mut mneme_store::Workspace,
    spec: AssertionSpec<'_>,
) -> TestResult {
    let sc = scope()?;
    let mut drafts = Vec::with_capacity(spec.evidence_specs.len().saturating_add(1));
    let mut ev_refs = Vec::with_capacity(spec.evidence_specs.len());
    for &(ev_id, ev_rev, src_id, src_rev) in spec.evidence_specs {
        drafts.push(mneme_memory::build_evidence(
            ev_id,
            ev_rev,
            &sc,
            mneme_memory::EvidenceOptions {
                assertion: spec.assertion_id,
                source: src_id,
                source_revision: src_rev,
                span: None,
                anchor: Some("excerpt"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::AuthoredStatement,
                ancestry: &[],
            },
        ));
        ev_refs.push(mneme_core::Reference::local(
            ev_id,
            mneme_core::RecordKind::Evidence,
        ));
    }
    drafts.push(mneme_memory::build_proposed_assertion(
        spec.assertion_id,
        spec.assertion_rev,
        &sc,
        mneme_memory::ProposedAssertionOptions {
            subject: mneme_core::fixtures::entity_id(),
            predicate: spec.predicate,
            value: mneme_core::Value::String(spec.value_text.to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: spec.asserted_by,
            valid_time: mneme_core::ValidTime::always(),
            evidence: &ev_refs,
            extraction: None,
            superseded_by: None,
        },
    ));
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch(spec.key, drafts, Vec::new())?)?;
    Ok(())
}

struct TransitionSpec<'a> {
    key: &'a str,
    assertion_id: mneme_core::RecordId,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    assertion_rev: mneme_core::RevisionId,
    kind: mneme_memory::DecisionKind,
    lifecycle: mneme_core::Lifecycle,
}

fn transition_assertion(
    workspace: &mut mneme_store::Workspace,
    spec: TransitionSpec<'_>,
) -> TestResult {
    let base = workspace.current_revision()?;
    let current = workspace
        .record_revisions(spec.assertion_id)?
        .last()
        .cloned()
        .ok_or("missing assertion")?;
    let decision = mneme_memory::build_decision(
        spec.decision_id,
        spec.decision_rev,
        &scope()?,
        mneme_memory::DecisionOptions {
            kind: spec.kind,
            target: spec.assertion_id,
            actor: "test-author",
            policy: "epistemic-v2-test/v1",
            input_revision: base,
            outcome: spec.lifecycle.symbol(),
            rationale: "test lifecycle transition",
            evidence: &[],
            related: &[],
        },
    );
    let updated = mneme_memory::build_assertion_revision(
        &current,
        spec.assertion_rev,
        spec.lifecycle,
        mneme_core::Reference::local(spec.decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine.commit(batch(spec.key, vec![decision, updated], Vec::new())?)?;
    Ok(())
}

fn run_mneme(args: &[&str]) -> TestResult<(i32, serde_json::Value)> {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?;
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(
        !stdout.trim().is_empty(),
        "expected JSON on stdout (exit={code}), stderr={stderr}"
    );
    let json: serde_json::Value = serde_json::from_str(&stdout)?;
    Ok((code, json))
}

#[test]
fn memory_lineage_collapses_paraphrase_chain_to_n_eff_one() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("ws");
    let mut ws = open_workspace(&root)?;
    seed_entity(&mut ws)?;

    // Three distinct-content sources A, B, C (paraphrases so content digests differ).
    let src_a = rid(0x11);
    let src_b = rid(0x12);
    let src_c = rid(0x13);
    commit_source(
        &mut ws,
        "src-a",
        src_a,
        rev(0x11),
        b"Primary lab observation alpha",
    )?;
    commit_source(
        &mut ws,
        "src-b",
        src_b,
        rev(0x12),
        b"Paraphrase beta summarizing alpha",
    )?;
    commit_source(
        &mut ws,
        "src-c",
        src_c,
        rev(0x13),
        b"Paraphrase gamma echoing beta",
    )?;

    let claim = rid(0x21);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "claim",
            assertion_id: claim,
            assertion_rev: rev(0x21),
            predicate: "finding",
            value_text: "alpha holds",
            asserted_by: "agent-1",
            evidence_specs: &[
                (rid(0x31), rev(0x31), src_a, rev(0x11)),
                (rid(0x32), rev(0x32), src_b, rev(0x12)),
                (rid(0x33), rev(0x33), src_c, rev(0x13)),
            ],
        },
    )?;
    drop(ws);

    let root_str = root.to_str().ok_or("utf8 path")?;
    let claim_hex = claim.to_hex();

    // Without read-set lineage observations, A, B, C appear as 3 independent roots.
    let (code_raw, raw_json) = run_mneme(&[
        "memory",
        "lineage",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--assertion",
        &claim_hex,
    ])?;
    assert_eq!(code_raw, 0);
    assert_eq!(raw_json["raw_count"], 3);
    assert_eq!(raw_json["independent_roots"], 3);
    assert_eq!(raw_json["n_eff"], 3);

    // Declare paraphrase chain A -> B -> C via --read-set-json.
    let read_set_path = temp.path().join("read-set.json");
    std::fs::write(
        &read_set_path,
        serde_json::to_vec(&serde_json::json!([
            { "producer_record": src_b.to_hex(), "read_set": [src_a.to_hex()] },
            { "producer_record": src_c.to_hex(), "read_set": [src_b.to_hex()] }
        ]))?,
    )?;
    let read_set_str = read_set_path.to_str().ok_or("utf8 path")?;

    let (code_collapsed, collapsed_json) = run_mneme(&[
        "memory",
        "lineage",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--assertion",
        &claim_hex,
        "--read-set-json",
        read_set_str,
    ])?;
    assert_eq!(code_collapsed, 0);
    assert_eq!(collapsed_json["raw_count"], 3);
    assert_eq!(collapsed_json["independent_roots"], 1);
    assert_eq!(collapsed_json["n_eff"], 1);
    assert_eq!(collapsed_json["n_eff_num"], "1");
    assert_eq!(collapsed_json["n_eff_denom"], "1");
    assert_eq!(
        collapsed_json["collapsed_chains"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        collapsed_json["collapsed_chains"][0]["root"],
        src_a.to_hex()
    );

    // Belief after collapse (1 independent support => 1/3) must be strictly lower than uncollapsed (3/5).
    let b_raw = raw_json["opinion"]["b"].as_f64().ok_or("b_raw")?;
    let b_collapsed = collapsed_json["opinion"]["b"]
        .as_f64()
        .ok_or("b_collapsed")?;
    assert!(
        b_collapsed < b_raw,
        "collapsed belief {b_collapsed} must be strictly less than uncollapsed {b_raw}"
    );
    Ok(())
}

#[test]
fn memory_calibration_discounts_hallucinating_producer_below_verified_oracle() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("ws");
    let mut ws = open_workspace(&root)?;
    seed_entity(&mut ws)?;

    let src_h = rid(0x41);
    let src_o = rid(0x42);
    commit_source(&mut ws, "src-h", src_h, rev(0x41), b"hallucinator note")?;
    commit_source(&mut ws, "src-o", src_o, rev(0x42), b"verified oracle note")?;

    let claim_h = rid(0x43);
    let claim_o = rid(0x44);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "claim-h",
            assertion_id: claim_h,
            assertion_rev: rev(0x43),
            predicate: "metric",
            value_text: "100x",
            asserted_by: "hallucinator",
            evidence_specs: &[(rid(0x45), rev(0x45), src_h, rev(0x41))],
        },
    )?;
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "claim-o",
            assertion_id: claim_o,
            assertion_rev: rev(0x44),
            predicate: "metric",
            value_text: "2x",
            asserted_by: "verified-oracle",
            evidence_specs: &[(rid(0x47), rev(0x47), src_o, rev(0x42))],
        },
    )?;
    drop(ws);

    let outcomes_path = temp.path().join("outcomes.json");
    std::fs::write(
        &outcomes_path,
        serde_json::to_vec(&serde_json::json!([
            { "producer_id": "hallucinator", "predicted_prob_ppm": 950000, "truth": "falsified", "source": "oracle-verdict" },
            { "producer_id": "hallucinator", "predicted_prob_ppm": 950000, "truth": "falsified", "source": "oracle-verdict" },
            { "producer_id": "hallucinator", "predicted_prob_ppm": 950000, "truth": "falsified", "source": "oracle-verdict" },
            { "producer_id": "hallucinator", "predicted_prob_ppm": 950000, "truth": "falsified", "source": "oracle-verdict" },
            { "producer_id": "verified-oracle", "predicted_prob_ppm": 950000, "truth": "verified", "source": "oracle-verdict" },
            { "producer_id": "verified-oracle", "predicted_prob_ppm": 950000, "truth": "verified", "source": "oracle-verdict" },
            { "producer_id": "verified-oracle", "predicted_prob_ppm": 950000, "truth": "verified", "source": "oracle-verdict" },
            { "producer_id": "verified-oracle", "predicted_prob_ppm": 950000, "truth": "verified", "source": "oracle-verdict" }
        ]))?,
    )?;

    let root_str = root.to_str().ok_or("utf8 path")?;
    let outcomes_str = outcomes_path.to_str().ok_or("utf8 path")?;

    let (code_h, json_h) = run_mneme(&[
        "memory",
        "calibration",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--outcomes-json",
        outcomes_str,
        "--assertion",
        &claim_h.to_hex(),
    ])?;
    assert_eq!(code_h, 0);

    let (code_o, json_o) = run_mneme(&[
        "memory",
        "calibration",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--outcomes-json",
        outcomes_str,
        "--assertion",
        &claim_o.to_hex(),
    ])?;
    assert_eq!(code_o, 0);

    let b_disc_h = json_h["assertion"]["discounted_opinion"]["b"]
        .as_f64()
        .ok_or("b_disc_h")?;
    let b_raw_h = json_h["assertion"]["raw_opinion"]["b"]
        .as_f64()
        .ok_or("b_raw_h")?;
    let b_disc_o = json_o["assertion"]["discounted_opinion"]["b"]
        .as_f64()
        .ok_or("b_disc_o")?;
    assert!(
        b_disc_h < b_raw_h,
        "hallucinator discounted belief {b_disc_h} must be strictly below raw {b_raw_h}"
    );
    assert!(
        b_disc_h < b_disc_o,
        "hallucinator discounted belief {b_disc_h} must be strictly below verified-oracle {b_disc_o}"
    );

    let producers = json_h["producers"].as_array().ok_or("producers array")?;
    let hall = producers
        .iter()
        .find(|p| p["producer_id"] == "hallucinator")
        .ok_or("hallucinator entry")?;
    let oracle = producers
        .iter()
        .find(|p| p["producer_id"] == "verified-oracle")
        .ok_or("oracle entry")?;
    assert!(
        hall["log_loss_milli"].as_u64().ok_or("hall ll")?
            > oracle["log_loss_milli"].as_u64().ok_or("oracle ll")?
    );
    Ok(())
}

#[test]
fn agent_audit_warrant_blocks_laundering_and_admits_hedged_claim() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("ws");
    let mut ws = open_workspace(&root)?;
    seed_entity(&mut ws)?;

    let src = rid(0x51);
    commit_source(&mut ws, "src", src, rev(0x51), b"premise evidence text")?;

    // 1. Proposed premise
    let proposed_claim = rid(0x52);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "proposed",
            assertion_id: proposed_claim,
            assertion_rev: rev(0x52),
            predicate: "hypothesis",
            value_text: "unverified",
            asserted_by: "agent-x",
            evidence_specs: &[(rid(0x53), rev(0x53), src, rev(0x51))],
        },
    )?;

    // 2. Disputed premise
    let disputed_claim = rid(0x55);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "disputed-init",
            assertion_id: disputed_claim,
            assertion_rev: rev(0x55),
            predicate: "status",
            value_text: "contested",
            asserted_by: "agent-x",
            evidence_specs: &[(rid(0x5b), rev(0x5b), src, rev(0x51))],
        },
    )?;
    transition_assertion(
        &mut ws,
        TransitionSpec {
            key: "disputed-dec",
            assertion_id: disputed_claim,
            decision_id: rid(0x56),
            decision_rev: rev(0x56),
            assertion_rev: rev(0x57),
            kind: mneme_memory::DecisionKind::ConflictResolution,
            lifecycle: mneme_core::Lifecycle::Disputed,
        },
    )?;

    // 3. Accepted premise (marked RegimeDrifted via --drifted-json)
    let drifted_claim = rid(0x58);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "drifted-init",
            assertion_id: drifted_claim,
            assertion_rev: rev(0x58),
            predicate: "benchmark",
            value_text: "fast",
            asserted_by: "agent-x",
            evidence_specs: &[(rid(0x5c), rev(0x5c), src, rev(0x51))],
        },
    )?;
    transition_assertion(
        &mut ws,
        TransitionSpec {
            key: "drifted-acc",
            assertion_id: drifted_claim,
            decision_id: rid(0x59),
            decision_rev: rev(0x59),
            assertion_rev: rev(0x5a),
            kind: mneme_memory::DecisionKind::Acceptance,
            lifecycle: mneme_core::Lifecycle::Accepted,
        },
    )?;
    drop(ws);

    let root_str = root.to_str().ok_or("utf8 path")?;

    // Case A: Launder Proposed -> Accepted (strict => exit code 2).
    let launder_proposed = temp.path().join("launder-proposed.json");
    std::fs::write(
        &launder_proposed,
        serde_json::to_vec(&serde_json::json!({
            "claimed_posture": "accepted",
            "claimed_belief_num": 1,
            "claimed_belief_denom": 4,
            "read_set": [proposed_claim.to_hex()]
        }))?,
    )?;
    let (code_a, json_a) = run_mneme(&[
        "agent",
        "audit-warrant",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--candidate-json",
        launder_proposed.to_str().ok_or("utf8")?,
        "--strict",
    ])?;
    assert_eq!(code_a, 2);
    assert_eq!(json_a["decision"], "downgraded_to_proposed");
    assert_eq!(json_a["admitted"], false);

    // Case B: Launder Disputed -> Accepted (strict => exit code 2, tainted_by_disputed_premise).
    let launder_disputed = temp.path().join("launder-disputed.json");
    std::fs::write(
        &launder_disputed,
        serde_json::to_vec(&serde_json::json!({
            "claimed_posture": "accepted",
            "claimed_belief_num": 0,
            "claimed_belief_denom": 1,
            "read_set": [disputed_claim.to_hex()]
        }))?,
    )?;
    let (code_b, json_b) = run_mneme(&[
        "agent",
        "audit-warrant",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--candidate-json",
        launder_disputed.to_str().ok_or("utf8")?,
        "--strict",
    ])?;
    assert_eq!(code_b, 2);
    assert_eq!(json_b["decision"], "downgraded_to_proposed");
    assert!(
        json_b["violations"]
            .as_array()
            .ok_or("violations")?
            .iter()
            .any(|v| v["kind"] == "tainted_by_disputed_premise")
    );

    // Case C: Launder RegimeDrifted -> Accepted (strict => exit code 2, tainted_by_regime_drift).
    let drifted_json = temp.path().join("drifted.json");
    std::fs::write(
        &drifted_json,
        serde_json::to_vec(&serde_json::json!([drifted_claim.to_hex()]))?,
    )?;
    let launder_drifted = temp.path().join("launder-drifted.json");
    std::fs::write(
        &launder_drifted,
        serde_json::to_vec(&serde_json::json!({
            "claimed_posture": "accepted",
            "claimed_belief_num": 0,
            "claimed_belief_denom": 1,
            "read_set": [drifted_claim.to_hex()]
        }))?,
    )?;
    let (code_c, json_c) = run_mneme(&[
        "agent",
        "audit-warrant",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--candidate-json",
        launder_drifted.to_str().ok_or("utf8")?,
        "--drifted-json",
        drifted_json.to_str().ok_or("utf8")?,
        "--strict",
    ])?;
    assert_eq!(code_c, 2);
    assert_eq!(json_c["decision"], "downgraded_to_proposed");
    assert!(
        json_c["violations"]
            .as_array()
            .ok_or("violations")?
            .iter()
            .any(|v| v["kind"] == "tainted_by_regime_drift")
    );

    // Case D: Faithful hedged claim grounded in Proposed premise => Admitted (exit code 0).
    let faithful = temp.path().join("faithful.json");
    std::fs::write(
        &faithful,
        serde_json::to_vec(&serde_json::json!({
            "claimed_posture": "unverified_proposal",
            "claimed_belief_num": 1,
            "claimed_belief_denom": 4,
            "read_set": [proposed_claim.to_hex()]
        }))?,
    )?;
    let (code_d, json_d) = run_mneme(&[
        "agent",
        "audit-warrant",
        "--root",
        root_str,
        "--scope",
        SCOPE_TEXT,
        "--candidate-json",
        faithful.to_str().ok_or("utf8")?,
        "--strict",
    ])?;
    assert_eq!(code_d, 0);
    assert_eq!(json_d["decision"], "admitted");
    assert_eq!(json_d["admitted"], true);
    Ok(())
}

#[test]
fn compile_context_emits_context_read_set_and_epistemic_posture() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("ws");
    let mut ws = open_workspace(&root)?;
    seed_entity(&mut ws)?;

    let src = rid(0x61);
    commit_source(
        &mut ws,
        "src",
        src,
        rev(0x61),
        b"quartz consensus protocol requires quorum replication",
    )?;

    let accepted_claim = rid(0x62);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "acc-init",
            assertion_id: accepted_claim,
            assertion_rev: rev(0x62),
            predicate: "protocol",
            value_text: "quartz quorum replication",
            asserted_by: "author-1",
            evidence_specs: &[(rid(0x63), rev(0x63), src, rev(0x61))],
        },
    )?;
    transition_assertion(
        &mut ws,
        TransitionSpec {
            key: "acc-dec",
            assertion_id: accepted_claim,
            decision_id: rid(0x65),
            decision_rev: rev(0x65),
            assertion_rev: rev(0x66),
            kind: mneme_memory::DecisionKind::Acceptance,
            lifecycle: mneme_core::Lifecycle::Accepted,
        },
    )?;

    let disputed_claim = rid(0x67);
    commit_assertion_with_evidence(
        &mut ws,
        AssertionSpec {
            key: "disp-init",
            assertion_id: disputed_claim,
            assertion_rev: rev(0x67),
            predicate: "protocol",
            value_text: "quartz primary-only replication",
            asserted_by: "author-2",
            evidence_specs: &[(rid(0x6a), rev(0x6a), src, rev(0x61))],
        },
    )?;
    transition_assertion(
        &mut ws,
        TransitionSpec {
            key: "disp-dec",
            assertion_id: disputed_claim,
            decision_id: rid(0x68),
            decision_rev: rev(0x68),
            assertion_rev: rev(0x69),
            kind: mneme_memory::DecisionKind::ConflictResolution,
            lifecycle: mneme_core::Lifecycle::Disputed,
        },
    )?;
    drop(ws);

    let session_path = temp.path().join("session.json");
    std::fs::write(
        &session_path,
        serde_json::to_vec(&serde_json::json!({
            "principal": "epistemic-agent",
            "workspace_root": root,
            "scopes": [SCOPE_TEXT]
        }))?,
    )?;

    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session_path.to_str().ok_or("utf8")?,
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;

    let mut stdin = child.stdin.take().ok_or("stdin")?;
    let stdout = child.stdout.take().ok_or("stdout")?;
    let mut reader = std::io::BufReader::new(stdout);

    let init_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" }
        }
    });
    writeln!(stdin, "{}", serde_json::to_string(&init_req)?)?;
    stdin.flush()?;
    let mut line = String::new();
    let _ = reader.read_line(&mut line)?;

    let call_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "mneme_compile_context",
            "arguments": {
                "contract_version": 1,
                "request_id": "req-epistemic-1",
                "scope": SCOPE_TEXT,
                "task": "quartz quorum replication",
                "as_of": "2026-01-01T00:00:00Z",
                "token_budget": 4096
            }
        }
    });
    writeln!(stdin, "{}", serde_json::to_string(&call_req)?)?;
    stdin.flush()?;
    line.clear();
    let _ = reader.read_line(&mut line)?;
    drop(stdin);
    let _ = child.wait()?;

    let response: serde_json::Value = serde_json::from_str(&line)?;
    let packet_text = response["result"]["content"][0]["text"]
        .as_str()
        .ok_or("packet text")?;
    let packet: serde_json::Value = serde_json::from_str(packet_text)?;
    assert_eq!(packet["format"], "mneme.context-packet");

    let read_set = packet["context_read_set"]
        .as_array()
        .ok_or("context_read_set array")?;
    assert!(
        !read_set.is_empty(),
        "context_read_set must list compiled record IDs"
    );
    assert!(
        read_set.iter().any(|id| id == &accepted_claim.to_hex()),
        "context_read_set should contain recalled accepted claim"
    );
    assert!(
        read_set.iter().any(|id| id == &src.to_hex()),
        "context_read_set should contain cited source"
    );

    let evidence = packet["evidence"].as_array().ok_or("evidence array")?;
    assert!(!evidence.is_empty(), "expected recalled evidence");
    for group in evidence {
        for support in group["supports"].as_array().ok_or("supports")? {
            assert!(
                support["epistemic_posture"].is_string(),
                "every support item must carry epistemic_posture"
            );
        }
    }

    let conflicts = packet["conflicts"].as_array().ok_or("conflicts array")?;
    assert!(
        !conflicts.is_empty(),
        "expected active conflict between accepted and disputed assertions"
    );
    assert_eq!(conflicts[0]["epistemic_posture"], "disputed");
    assert!(
        packet["abstention_note"].is_string(),
        "packet with active conflicts must carry abstention_note"
    );
    Ok(())
}
