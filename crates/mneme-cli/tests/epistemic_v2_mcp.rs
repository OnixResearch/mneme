//! End-to-end stdio MCP integration tests for Wave 16 Epistemic Engine 2.0
//! tools and automatic anti-laundering warrant enforcement on `mneme_record`.
#![allow(unknown_lints, no_unwrap)]
#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

fn scope(local: &str) -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, local).expect("scope")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

struct McpSession {
    child: std::process::Child,
    lines: std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
}

impl McpSession {
    fn spawn(session_path: &std::path::Path, extra_args: &[&str]) -> Self {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"));
        command
            .args(["agent", "mcp", "--session"])
            .arg(session_path)
            .args(extra_args)
            .env_remove("MNEME_MCP_CODE_MODE")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let mut child = command.spawn().expect("spawn mneme agent mcp");
        let stdout = child.stdout.take().expect("stdout");
        Self {
            child,
            lines: std::io::BufReader::new(stdout).lines(),
        }
    }

    fn send_json(&mut self, request: &serde_json::Value) -> serde_json::Value {
        let serialized = serde_json::to_string(request).expect("serialize request");
        self.send_raw(&serialized)
    }

    fn send_raw(&mut self, line: &str) -> serde_json::Value {
        {
            let stdin = self.child.stdin.as_mut().expect("stdin");
            writeln!(stdin, "{line}").expect("write request");
            stdin.flush().expect("flush request");
        }
        let reply = self
            .lines
            .next()
            .expect("response line")
            .expect("read response");
        serde_json::from_str(&reply).expect("parse response JSON")
    }

    fn list_tools(&mut self, id: u64) -> serde_json::Value {
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/list",
            "params": {}
        }))
    }

    fn call_tool(
        &mut self,
        id: u64,
        name: &str,
        arguments: serde_json::Value,
    ) -> serde_json::Value {
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments
            }
        }))
    }

    fn call_code_mode(
        &mut self,
        id: u64,
        tool: &str,
        arguments: serde_json::Value,
    ) -> serde_json::Value {
        self.call_tool(
            id,
            "mneme_execute_tool",
            serde_json::json!({
                "tool": tool,
                "arguments": arguments
            }),
        )
    }

    fn finish(mut self) -> bool {
        drop(self.child.stdin.take());
        self.child.wait().expect("wait").success()
    }
}

fn tool_json(response: &serde_json::Value) -> serde_json::Value {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("MCP tool text content");
    serde_json::from_str(text).expect("parse tool JSON text")
}

fn write_session(path: &std::path::Path, root: &std::path::Path, scopes: &[&str]) {
    let body = serde_json::json!({
        "principal": "epistemic-mcp-test-agent",
        "workspace_root": root,
        "scopes": scopes
    });
    std::fs::write(
        path,
        serde_json::to_string_pretty(&body).expect("serialize session"),
    )
    .expect("write session");
}

fn commit_batch(
    workspace: &mut mneme_store::Workspace,
    sc: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> mneme_core::WorkspaceRevisionId {
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit(mneme_memory::Batch {
            actor: "epistemic-seed".to_owned(),
            scope: sc.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs,
            publications: Vec::new(),
        })
        .expect("commit batch");
    workspace.current_revision().expect("head revision")
}

fn seed_entity(
    workspace: &mut mneme_store::Workspace,
    sc: &mneme_core::ScopeId,
    entity_id: mneme_core::RecordId,
    entity_rev: mneme_core::RevisionId,
    label: &str,
) {
    let template = mneme_core::fixtures::entity();
    let mut payload = template.payload;
    let _ = payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string(label),
    );
    let draft = mneme_store::RecordDraft {
        schema_version: template.schema_version,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: entity_rev,
        predecessor: None,
        scope: sc.clone(),
        payload,
    };
    commit_batch(
        workspace,
        sc,
        &format!("seed-entity-{label}"),
        vec![draft],
        Vec::new(),
    );
}

fn seed_source(
    workspace: &mut mneme_store::Workspace,
    sc: &mneme_core::ScopeId,
    key: &str,
    entity_id: mneme_core::RecordId,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    text: &[u8],
) {
    let (source, blob) = mneme_memory::build_source(
        source_id,
        source_rev,
        sc,
        mneme_memory::SourceOptions {
            bytes: text,
            media_type: "text/plain",
            entity: Some(entity_id),
            path_hint: Some("note.txt"),
        },
    )
    .expect("build source");
    commit_batch(workspace, sc, key, vec![source], vec![blob]);
}

struct AssertionDraftSpec<'a> {
    scope: &'a mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    subject: mneme_core::RecordId,
    predicate: &'a str,
    value: mneme_core::Value,
    asserted_by: &'a str,
    evidence: &'a [mneme_core::RecordId],
    envelope: Option<&'a mneme_datalog::ValidityEnvelope>,
}

fn build_assertion_draft(spec: AssertionDraftSpec<'_>) -> mneme_store::RecordDraft {
    let refs: Vec<mneme_core::Reference> = spec
        .evidence
        .iter()
        .map(|&id| mneme_core::Reference::local(id, mneme_core::RecordKind::Evidence))
        .collect();
    let mut draft = mneme_memory::build_proposed_assertion(
        spec.record_id,
        spec.revision_id,
        spec.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: spec.subject,
            predicate: spec.predicate,
            value: spec.value,
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: spec.asserted_by,
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &refs,
            extraction: None,
            superseded_by: None,
        },
    );
    if let Some(valid_env) = spec.envelope {
        let _ = draft.payload.insert(
            mneme_core::Symbol::from("validity-envelope"),
            valid_env.to_preserves_value(),
        );
    }
    draft
}

fn accept_assertion(
    workspace: &mut mneme_store::Workspace,
    sc: &mneme_core::ScopeId,
    key: &str,
    assertion_id: mneme_core::RecordId,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    accepted_rev: mneme_core::RevisionId,
) -> mneme_core::WorkspaceRevisionId {
    let base = workspace.current_revision().expect("base");
    let current = workspace
        .record_revisions(assertion_id)
        .expect("revisions")
        .last()
        .cloned()
        .expect("current assertion");
    let decision = mneme_memory::build_decision(
        decision_id,
        decision_rev,
        sc,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: assertion_id,
            actor: "epistemic-seed",
            policy: "epistemic-mcp-test/v1",
            input_revision: base,
            outcome: mneme_core::Lifecycle::Accepted.symbol(),
            rationale: "seed accepted assertion",
            evidence: &[],
            related: &[],
        },
    );
    let updated = mneme_memory::build_assertion_revision(
        &current,
        accepted_rev,
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    commit_batch(workspace, sc, key, vec![decision, updated], Vec::new())
}

fn draft_to_tagged_json(draft: mneme_store::RecordDraft) -> serde_json::Value {
    let envelope = mneme_core::RecordEnvelope {
        schema_version: draft.schema_version,
        kind: draft.kind,
        record_id: draft.record_id,
        revision_id: draft.revision_id,
        predecessor: draft.predecessor,
        scope: draft.scope,
        recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(5_000), 1),
        payload: draft.payload,
    };
    mneme_core::encode_document(&envelope.to_value())["value"].clone()
}

struct SeededFixture {
    _dir: tempfile::TempDir,
    session_path: std::path::PathBuf,
    entity_cedar: mneme_core::RecordId,
    src_root: mneme_core::RecordId,
    src_derived: mneme_core::RecordId,
    a_lineage: mneme_core::RecordId,
    a_proposed: mneme_core::RecordId,
    a_drifted: mneme_core::RecordId,
    a_clean: mneme_core::RecordId,
    a_secret: mneme_core::RecordId,
    rev_before_second_evidence: mneme_core::WorkspaceRevisionId,
    head_revision: mneme_core::WorkspaceRevisionId,
}

fn build_seeded_fixture() -> SeededFixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("workspace");
    let mut ws = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("create workspace");

    let sc_cedar = scope("cedar");
    let sc_secret = scope("secret");

    let entity_cedar = rid(0x10);
    let entity_secret = rid(0x11);
    let src_root = rid(0x20);
    let src_derived = rid(0x21);
    let ev_1 = rid(0x30);
    let ev_2 = rid(0x31);
    let a_lineage = rid(0x40);
    let a_proposed = rid(0x41);
    let a_drifted = rid(0x42);
    let a_world = rid(0x43);
    let a_clean = rid(0x44);
    let a_secret = rid(0x45);

    seed_entity(&mut ws, &sc_cedar, entity_cedar, rev(0x10), "cedar-svc");
    seed_entity(&mut ws, &sc_secret, entity_secret, rev(0x11), "secret-svc");

    seed_source(
        &mut ws,
        &sc_cedar,
        "src-root",
        entity_cedar,
        src_root,
        rev(0x20),
        b"primary measurement root",
    );
    seed_source(
        &mut ws,
        &sc_cedar,
        "src-derived",
        entity_cedar,
        src_derived,
        rev(0x21),
        b"secondary summary derived from root",
    );

    // Step 1: Commit a_lineage with initial single evidence ev_1.
    let ev1_draft = mneme_memory::build_evidence(
        ev_1,
        rev(0x30),
        &sc_cedar,
        mneme_memory::EvidenceOptions {
            assertion: a_lineage,
            source: src_root,
            source_revision: rev(0x20),
            span: None,
            anchor: Some("root"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let a_lineage_v1 = build_assertion_draft(AssertionDraftSpec {
        scope: &sc_cedar,
        record_id: a_lineage,
        revision_id: rev(0x40),
        subject: entity_cedar,
        predicate: "cache_hit_rate",
        value: mneme_core::Value::string("high"),
        asserted_by: "producer-alpha",
        evidence: &[ev_1],
        envelope: None,
    });
    let rev_before_second_evidence = commit_batch(
        &mut ws,
        &sc_cedar,
        "seed-a-lineage-v1",
        vec![ev1_draft, a_lineage_v1],
        Vec::new(),
    );

    // Step 2: Add derived evidence ev_2 linked to src_derived, then accept.
    let ev2_draft = mneme_memory::build_evidence(
        ev_2,
        rev(0x31),
        &sc_cedar,
        mneme_memory::EvidenceOptions {
            assertion: a_lineage,
            source: src_derived,
            source_revision: rev(0x21),
            span: None,
            anchor: Some("derived"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let mut a_lineage_v2 = build_assertion_draft(AssertionDraftSpec {
        scope: &sc_cedar,
        record_id: a_lineage,
        revision_id: rev(0x47),
        subject: entity_cedar,
        predicate: "cache_hit_rate",
        value: mneme_core::Value::string("high"),
        asserted_by: "producer-alpha",
        evidence: &[ev_1, ev_2],
        envelope: None,
    });
    a_lineage_v2.predecessor = Some(rev(0x40));
    commit_batch(
        &mut ws,
        &sc_cedar,
        "seed-a-lineage-v2",
        vec![ev2_draft, a_lineage_v2],
        Vec::new(),
    );
    accept_assertion(
        &mut ws,
        &sc_cedar,
        "accept-a-lineage-v2",
        a_lineage,
        rid(0x91),
        rev(0x91),
        rev(0x48),
    );

    // Step 3: Commit Proposed assertion, Accepted assertion with validity envelope (vault_size <= 100),
    // world-state assertion (vault_size = 500 -> triggers live drift!), and clean Accepted assertion.
    let envelope = mneme_datalog::ValidityEnvelope::new(vec![mneme_datalog::RegimePredicate::new(
        "vault_size",
        mneme_datalog::RegimeOp::Lte,
        mneme_datalog::RegimeExpected::Single(mneme_datalog::RegimeValue::integer(100)),
    )]);
    commit_batch(
        &mut ws,
        &sc_cedar,
        "seed-epistemic-assertions",
        vec![
            build_assertion_draft(AssertionDraftSpec {
                scope: &sc_cedar,
                record_id: a_proposed,
                revision_id: rev(0x41),
                subject: entity_cedar,
                predicate: "unverified_note",
                value: mneme_core::Value::string("tentative"),
                asserted_by: "producer-beta",
                evidence: &[],
                envelope: None,
            }),
            build_assertion_draft(AssertionDraftSpec {
                scope: &sc_cedar,
                record_id: a_drifted,
                revision_id: rev(0x42),
                subject: entity_cedar,
                predicate: "small_vault_fast_path",
                value: mneme_core::Value::string("enabled"),
                asserted_by: "producer-alpha",
                evidence: &[],
                envelope: Some(&envelope),
            }),
            build_assertion_draft(AssertionDraftSpec {
                scope: &sc_cedar,
                record_id: a_world,
                revision_id: rev(0x43),
                subject: entity_cedar,
                predicate: "vault_size",
                value: mneme_core::Value::integer(500),
                asserted_by: "telemetry",
                evidence: &[],
                envelope: None,
            }),
            build_assertion_draft(AssertionDraftSpec {
                scope: &sc_cedar,
                record_id: a_clean,
                revision_id: rev(0x44),
                subject: entity_cedar,
                predicate: "clean_invariant",
                value: mneme_core::Value::string("verified"),
                asserted_by: "producer-alpha",
                evidence: &[],
                envelope: None,
            }),
        ],
        Vec::new(),
    );
    accept_assertion(
        &mut ws,
        &sc_cedar,
        "accept-a-drifted",
        a_drifted,
        rid(0x92),
        rev(0x92),
        rev(0x52),
    );
    accept_assertion(
        &mut ws,
        &sc_cedar,
        "accept-a-world",
        a_world,
        rid(0x93),
        rev(0x93),
        rev(0x53),
    );
    accept_assertion(
        &mut ws,
        &sc_cedar,
        "accept-a-clean",
        a_clean,
        rid(0x94),
        rev(0x94),
        rev(0x54),
    );

    // Step 4: Commit a foreign-scope assertion in `project:secret` (unauthorized).
    commit_batch(
        &mut ws,
        &sc_secret,
        "seed-secret-assertion",
        vec![build_assertion_draft(AssertionDraftSpec {
            scope: &sc_secret,
            record_id: a_secret,
            revision_id: rev(0x45),
            subject: entity_secret,
            predicate: "classified_flag",
            value: mneme_core::Value::string("secret"),
            asserted_by: "secret-agent",
            evidence: &[],
            envelope: None,
        })],
        Vec::new(),
    );
    let head_revision = accept_assertion(
        &mut ws,
        &sc_secret,
        "accept-a-secret",
        a_secret,
        rid(0x95),
        rev(0x95),
        rev(0x55),
    );
    drop(ws);

    let session_path = dir.path().join("session.json");
    write_session(&session_path, &root, &["project:cedar"]);

    SeededFixture {
        _dir: dir,
        session_path,
        entity_cedar,
        src_root,
        src_derived,
        a_lineage,
        a_proposed,
        a_drifted,
        a_clean,
        a_secret,
        rev_before_second_evidence,
        head_revision,
    }
}

#[derive(Clone, Copy)]
enum TransportMode {
    FullCatalog,
    CodeMode,
}

fn exercise_all_eight_tools(mcp: &mut McpSession, fixture: &SeededFixture, mode: TransportMode) {
    let mut next_id = 100_u64;
    let mut invoke = |tool: &str, args: serde_json::Value| -> serde_json::Value {
        next_id += 1;
        match mode {
            TransportMode::CodeMode => mcp.call_code_mode(next_id, tool, args),
            TransportMode::FullCatalog => mcp.call_tool(next_id, tool, args),
        }
    };

    // 1. mneme_lineage: derived evidence collapses to 1 independent root when read_set links them.
    let lineage_resp = invoke(
        "mneme_lineage",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-lineage-1",
            "scope": "project:cedar",
            "assertion": fixture.a_lineage.to_hex(),
            "read_set_observations": [
                {
                    "producer_record": fixture.src_derived.to_hex(),
                    "read_set": [fixture.src_root.to_hex()]
                }
            ]
        }),
    );
    assert_eq!(lineage_resp["result"]["isError"], false, "{lineage_resp}");
    let lineage_doc = tool_json(&lineage_resp);
    assert_eq!(lineage_doc["format"], "mneme.epistemic-lineage");
    assert_eq!(lineage_doc["raw_count"], 2);
    assert_eq!(lineage_doc["independent_roots"], 1);
    assert_eq!(lineage_doc["n_eff"], 1);

    // 2. mneme_calibration: Brier / log-loss & trust discounting.
    let cal_resp = invoke(
        "mneme_calibration",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-cal-1",
            "scope": "project:cedar",
            "assertion": fixture.a_lineage.to_hex(),
            "outcomes": [
                { "producer_id": "producer-alpha", "predicted_prob_ppm": 950000, "truth": "falsified" },
                { "producer_id": "producer-alpha", "predicted_prob_ppm": 900000, "truth": "falsified" },
                { "producer_id": "producer-good", "predicted_prob_ppm": 900000, "truth": "verified" }
            ]
        }),
    );
    assert_eq!(cal_resp["result"]["isError"], false, "{cal_resp}");
    let cal_doc = tool_json(&cal_resp);
    assert_eq!(cal_doc["format"], "mneme.epistemic-calibration");
    assert_eq!(cal_doc["producers"].as_array().expect("producers").len(), 2);
    assert_eq!(cal_doc["assertion"]["producer_id"], "producer-alpha");
    assert!(cal_doc["assertion"]["discounted_opinion"]["u"].is_number());

    // 3. mneme_regime_status: detects live drift on a_drifted and O(Delta) recovery.
    let regime_resp = invoke(
        "mneme_regime_status",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-regime-1",
            "scope": "project:cedar"
        }),
    );
    assert_eq!(regime_resp["result"]["isError"], false, "{regime_resp}");
    let regime_doc = tool_json(&regime_resp);
    assert_eq!(regime_doc["format"], "mneme.epistemic-regime-status");
    assert_eq!(regime_doc["summary"]["drifted"], 1);

    let regime_delta_resp = invoke(
        "mneme_regime_status",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-regime-2",
            "scope": "project:cedar",
            "delta": {
                "vault_size": { "kind": "integer", "value": 50 }
            }
        }),
    );
    assert_eq!(
        regime_delta_resp["result"]["isError"], false,
        "{regime_delta_resp}"
    );
    let regime_delta_doc = tool_json(&regime_delta_resp);
    assert_eq!(regime_delta_doc["summary"]["drifted"], 0);
    assert_eq!(regime_delta_doc["summary"]["current"], 1);
    assert!(
        !regime_delta_doc["transitions"]
            .as_array()
            .expect("transitions")
            .is_empty()
    );

    // 4. mneme_check_bounds: quantitative MetricBound contradiction attack synthesis.
    let bound = mneme_datalog::MetricBound {
        record_id: fixture.a_clean,
        entity: "cedar-svc".to_owned(),
        metric: "latency_p99".to_owned(),
        op: mneme_datalog::BoundOp::Le,
        threshold: mneme_datalog::ScaledQuantity::integer(10, "ms"),
        regime: None,
    };
    let obs = mneme_datalog::MetricObservation {
        record_id: fixture.a_lineage,
        entity: "cedar-svc".to_owned(),
        metric: "latency_p99".to_owned(),
        observed: mneme_datalog::ScaledQuantity::integer(25, "ms"),
        regime: None,
        from_oracle_verdict: true,
    };
    let bounds_resp = invoke(
        "mneme_check_bounds",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-bounds-1",
            "scope": "project:cedar",
            "bounds": [bound],
            "observations": [obs]
        }),
    );
    assert_eq!(bounds_resp["result"]["isError"], false, "{bounds_resp}");
    let bounds_doc = tool_json(&bounds_resp);
    assert_eq!(bounds_doc["format"], "mneme.epistemic-bounds-check");
    assert_eq!(bounds_doc["bounds_checked"], 1);
    assert_eq!(bounds_doc["observations_checked"], 1);
    assert!(bounds_doc["attack_count"].as_u64().expect("attack_count") >= 1);

    // 5. mneme_plan_experiments: Epistemic Debt & exact rational VOI ranking.
    let plan_resp = invoke(
        "mneme_plan_experiments",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-plan-1",
            "scope": "project:cedar",
            "candidates": [
                {
                    "experiment_id": "exp-cheap-drifted",
                    "target_records": [fixture.a_drifted.to_hex()],
                    "oracle_kind": "benchmark",
                    "cost_units": 1,
                    "expected_uncertainty_reduction_milli": 500,
                    "expected_conflict_reduction_milli": 100
                },
                {
                    "experiment_id": "exp-expensive-clean",
                    "target_records": [fixture.a_clean.to_hex()],
                    "oracle_kind": "audit",
                    "cost_units": 10,
                    "expected_uncertainty_reduction_milli": 100,
                    "expected_conflict_reduction_milli": 0
                }
            ]
        }),
    );
    assert_eq!(plan_resp["result"]["isError"], false, "{plan_resp}");
    let plan_doc = tool_json(&plan_resp);
    assert_eq!(plan_doc["format"], "mneme.epistemic-plan-experiments");
    assert!(
        plan_doc["drifted"]
            .as_array()
            .expect("drifted")
            .iter()
            .any(|v| v == fixture.a_drifted.to_hex().as_str())
    );
    let ranked = plan_doc["ranked_experiments"].as_array().expect("ranked");
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0]["experiment_id"], "exp-cheap-drifted");

    // 6. mneme_causal_audit: confounded -> backdoor adjusted.
    let causal_graph = serde_json::json!({
        "observed": ["Z", "X", "Y"],
        "causes": [["Z", "X"], ["Z", "Y"], ["X", "Y"]]
    });
    let confounded_resp = invoke(
        "mneme_causal_audit",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-causal-1",
            "scope": "project:cedar",
            "treatment": "X",
            "outcome": "Y",
            "graph": causal_graph
        }),
    );
    assert_eq!(
        confounded_resp["result"]["isError"], false,
        "{confounded_resp}"
    );
    let confounded_doc = tool_json(&confounded_resp);
    assert_eq!(confounded_doc["format"], "mneme.epistemic-causal-audit");
    assert_eq!(confounded_doc["status"], "confounded");
    assert_eq!(confounded_doc["identified"], false);
    assert_eq!(
        confounded_doc["minimal_adjustment_sets"],
        serde_json::json!([["Z"]])
    );

    let adjusted_resp = invoke(
        "mneme_causal_audit",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-causal-2",
            "scope": "project:cedar",
            "treatment": "X",
            "outcome": "Y",
            "adjusted": ["Z"],
            "graph": causal_graph
        }),
    );
    assert_eq!(adjusted_resp["result"]["isError"], false, "{adjusted_resp}");
    let adjusted_doc = tool_json(&adjusted_resp);
    assert_eq!(adjusted_doc["status"], "identified_backdoor_adjusted");
    assert_eq!(adjusted_doc["identified"], true);

    // 7. mneme_decompose_disagreement: regime-divergent & revision-based evidence delta.
    let regime_disagree_resp = invoke(
        "mneme_decompose_disagreement",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-disagree-1",
            "scope": "project:cedar",
            "assertion": fixture.a_lineage.to_hex(),
            "regime_a": "small-vault",
            "regime_b": "large-vault"
        }),
    );
    assert_eq!(
        regime_disagree_resp["result"]["isError"], false,
        "{regime_disagree_resp}"
    );
    let regime_disagree_doc = tool_json(&regime_disagree_resp);
    assert_eq!(
        regime_disagree_doc["format"],
        "mneme.epistemic-decompose-disagreement"
    );
    assert_eq!(
        regime_disagree_doc["classification"]["kind"],
        "regime-divergent"
    );

    let rev_disagree_resp = invoke(
        "mneme_decompose_disagreement",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-disagree-2",
            "scope": "project:cedar",
            "assertion": fixture.a_lineage.to_hex(),
            "revision_a": fixture.rev_before_second_evidence.to_hex(),
            "revision_b": fixture.head_revision.to_hex()
        }),
    );
    assert_eq!(
        rev_disagree_resp["result"]["isError"], false,
        "{rev_disagree_resp}"
    );
    let rev_disagree_doc = tool_json(&rev_disagree_resp);
    assert_eq!(
        rev_disagree_doc["evidence_only_in_b"]
            .as_array()
            .expect("only in b")
            .len(),
        1
    );

    // 8. mneme_audit_warrant: catches escalation from Proposed and live RegimeDrifted.
    let warrant_fail_resp = invoke(
        "mneme_audit_warrant",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-warrant-1",
            "scope": "project:cedar",
            "claimed_posture": "accepted",
            "read_set": [fixture.a_proposed.to_hex(), fixture.a_drifted.to_hex()]
        }),
    );
    assert_eq!(
        warrant_fail_resp["result"]["isError"], false,
        "{warrant_fail_resp}"
    );
    let warrant_fail_doc = tool_json(&warrant_fail_resp);
    assert_eq!(warrant_fail_doc["format"], "mneme.epistemic-warrant-audit");
    assert_eq!(warrant_fail_doc["decision"], "downgraded_to_proposed");
    assert_eq!(warrant_fail_doc["admitted"], false);
    let violating = warrant_fail_doc["violating_premises"]
        .as_array()
        .expect("violating_premises");
    assert!(
        violating
            .iter()
            .any(|v| v == fixture.a_proposed.to_hex().as_str())
    );
    assert!(
        violating
            .iter()
            .any(|v| v == fixture.a_drifted.to_hex().as_str())
    );

    let warrant_ok_resp = invoke(
        "mneme_audit_warrant",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-warrant-2",
            "scope": "project:cedar",
            "claimed_posture": "unverified_proposal",
            "read_set": [fixture.a_proposed.to_hex(), fixture.a_drifted.to_hex()]
        }),
    );
    assert_eq!(
        warrant_ok_resp["result"]["isError"], false,
        "{warrant_ok_resp}"
    );
    let warrant_ok_doc = tool_json(&warrant_ok_resp);
    assert_eq!(warrant_ok_doc["decision"], "admitted");
    assert_eq!(warrant_ok_doc["admitted"], true);
}

#[test]
fn all_eight_epistemic_tools_work_in_full_catalog_and_code_mode() {
    let fixture = build_seeded_fixture();

    // Part A: Full-catalog mode advertises all 44 tools and executes all 8 epistemic tools directly.
    let mut full_mcp = McpSession::spawn(&fixture.session_path, &["--full-catalog"]);
    let list_resp = full_mcp.list_tools(1);
    let tools = list_resp["result"]["tools"].as_array().expect("tools list");
    assert_eq!(tools.len(), 44);
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for expected in [
        "mneme_lineage",
        "mneme_calibration",
        "mneme_regime_status",
        "mneme_check_bounds",
        "mneme_plan_experiments",
        "mneme_causal_audit",
        "mneme_decompose_disagreement",
        "mneme_audit_warrant",
    ] {
        assert!(names.contains(&expected), "missing {expected}");
    }
    exercise_all_eight_tools(&mut full_mcp, &fixture, TransportMode::FullCatalog);
    assert!(full_mcp.finish());

    // Part B: Default Code Mode advertises only 2 tools, discovers all 8 via mneme_search_tools,
    // and executes all 8 via mneme_execute_tool.
    let mut cm_mcp = McpSession::spawn(&fixture.session_path, &[]);
    let cm_list = cm_mcp.list_tools(1);
    let cm_tools = cm_list["result"]["tools"].as_array().expect("cm tools");
    assert_eq!(cm_tools.len(), 2);

    let search = cm_mcp.call_tool(
        2,
        "mneme_search_tools",
        serde_json::json!({
            "category": "epistemic",
            "limit": 16
        }),
    );
    assert_eq!(search["result"]["isError"], false, "{search}");
    let search_doc = tool_json(&search);
    assert_eq!(search_doc["total_catalog_tools"], 44);
    assert_eq!(search_doc["returned"], 8);
    assert_eq!(search_doc["truncated"], false);

    exercise_all_eight_tools(&mut cm_mcp, &fixture, TransportMode::CodeMode);
    assert!(cm_mcp.finish());
}

#[test]
fn epistemic_tools_enforce_scope_confinement_and_reject_invalid_arguments() {
    let fixture = build_seeded_fixture();
    let mut mcp = McpSession::spawn(&fixture.session_path, &["--full-catalog"]);

    let sample_calls: BTreeMap<&str, serde_json::Value> = BTreeMap::from([
        (
            "mneme_lineage",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-1",
                "scope": "project:secret",
                "assertion": fixture.a_secret.to_hex()
            }),
        ),
        (
            "mneme_calibration",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-2",
                "scope": "project:secret"
            }),
        ),
        (
            "mneme_regime_status",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-3",
                "scope": "project:secret"
            }),
        ),
        (
            "mneme_check_bounds",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-4",
                "scope": "project:secret"
            }),
        ),
        (
            "mneme_plan_experiments",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-5",
                "scope": "project:secret"
            }),
        ),
        (
            "mneme_causal_audit",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-6",
                "scope": "project:secret",
                "treatment": "X",
                "outcome": "Y"
            }),
        ),
        (
            "mneme_decompose_disagreement",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-7",
                "scope": "project:secret",
                "assertion": fixture.a_secret.to_hex()
            }),
        ),
        (
            "mneme_audit_warrant",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "s-8",
                "scope": "project:secret",
                "claimed_posture": "accepted",
                "read_set": [fixture.a_secret.to_hex()]
            }),
        ),
    ]);

    let mut req_id = 1_u64;
    for (tool, args) in &sample_calls {
        // 1. Unauthorized scope is refused on every tool.
        req_id += 1;
        let denied = mcp.call_tool(req_id, tool, args.clone());
        assert_eq!(
            denied["result"]["isError"], true,
            "expected scope denial for {tool}: {denied}"
        );

        // 2. Unknown property is rejected fail-closed on every tool.
        let mut bad_prop = args.clone();
        bad_prop["scope"] = serde_json::json!("project:cedar");
        bad_prop["unexpected_field"] = serde_json::json!(true);
        req_id += 1;
        let bad_resp = mcp.call_tool(req_id, tool, bad_prop);
        assert_eq!(
            bad_resp["result"]["isError"], true,
            "expected unknown-field rejection for {tool}: {bad_resp}"
        );

        // 3. Unsupported contract_version is rejected on every tool.
        let mut bad_ver = args.clone();
        bad_ver["scope"] = serde_json::json!("project:cedar");
        bad_ver["contract_version"] = serde_json::json!(99);
        req_id += 1;
        let ver_resp = mcp.call_tool(req_id, tool, bad_ver);
        assert_eq!(
            ver_resp["result"]["isError"], true,
            "expected version rejection for {tool}: {ver_resp}"
        );

        // 4. Out-of-range max_output_bytes is rejected on every tool.
        let mut bad_out = args.clone();
        bad_out["scope"] = serde_json::json!("project:cedar");
        bad_out["max_output_bytes"] = serde_json::json!(16);
        req_id += 1;
        let out_resp = mcp.call_tool(req_id, tool, bad_out);
        assert_eq!(
            out_resp["result"]["isError"], true,
            "expected max_output_bytes rejection for {tool}: {out_resp}"
        );
    }

    // 5. Cross-scope assertion ID in authorized scope cannot see foreign records.
    req_id += 1;
    let foreign_lineage = mcp.call_tool(
        req_id,
        "mneme_lineage",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "foreign-lineage",
            "scope": "project:cedar",
            "assertion": fixture.a_secret.to_hex()
        }),
    );
    assert_eq!(foreign_lineage["result"]["isError"], true);

    // 6. Unauthorized scope_b in mneme_decompose_disagreement is refused.
    req_id += 1;
    let foreign_scope_b = mcp.call_tool(
        req_id,
        "mneme_decompose_disagreement",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "foreign-scope-b",
            "scope": "project:cedar",
            "scope_b": "project:secret",
            "assertion": fixture.a_lineage.to_hex()
        }),
    );
    assert_eq!(foreign_scope_b["result"]["isError"], true);

    // 7. Duplicate JSON keys are rejected fail-closed.
    let dup_raw = r#"{"jsonrpc":"2.0","id":900,"method":"tools/call","params":{"name":"mneme_regime_status","arguments":{"contract_version":1,"contract_version":1,"request_id":"dup","scope":"project:cedar"}}}"#;
    let dup_resp = mcp.send_raw(dup_raw);
    assert_eq!(dup_resp["result"]["isError"], true);

    // 8. Invalid hex record ID and invalid posture are rejected.
    req_id += 1;
    let bad_hex = mcp.call_tool(
        req_id,
        "mneme_lineage",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "bad-hex",
            "scope": "project:cedar",
            "assertion": "not-a-valid-hex-id"
        }),
    );
    assert_eq!(bad_hex["result"]["isError"], true);

    req_id += 1;
    let bad_posture = mcp.call_tool(
        req_id,
        "mneme_audit_warrant",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "bad-posture",
            "scope": "project:cedar",
            "claimed_posture": "super_certain",
            "read_set": []
        }),
    );
    assert_eq!(bad_posture["result"]["isError"], true);

    assert!(mcp.finish());
}

#[test]
fn mneme_record_enforces_live_anti_laundering_warrant_guard() {
    let fixture = build_seeded_fixture();
    let sc_cedar = scope("cedar");
    let mut mcp = McpSession::spawn(&fixture.session_path, &["--full-catalog"]);

    let make_candidate_record =
        |record_id: mneme_core::RecordId, rev_id: mneme_core::RevisionId, text: &str| {
            let draft = build_assertion_draft(AssertionDraftSpec {
                scope: &sc_cedar,
                record_id,
                revision_id: rev_id,
                subject: fixture.entity_cedar,
                predicate: "synthesized_claim",
                value: mneme_core::Value::string(text),
                asserted_by: "mcp-agent",
                evidence: &[],
                envelope: None,
            });
            draft_to_tagged_json(draft)
        };

    // 1. Attempting to launder a Proposed premise as claimed_posture: "accepted" is blocked.
    let blocked_proposed_id = rid(0xa1);
    let blocked_proposed = mcp.call_tool(
        1,
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "warrant-block-proposed",
            "scope": "project:cedar",
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "key-block-proposed",
            "records": [make_candidate_record(blocked_proposed_id, rev(0xa1), "laundered from proposed")],
            "read_set": [fixture.a_proposed.to_hex()],
            "claimed_posture": "accepted"
        }),
    );
    assert_eq!(
        blocked_proposed["result"]["isError"], true,
        "{blocked_proposed}"
    );
    let blocked_proposed_doc = tool_json(&blocked_proposed);
    assert_eq!(
        blocked_proposed_doc["warrant_audit"]["decision"],
        "downgraded_to_proposed"
    );
    assert_eq!(blocked_proposed_doc["warrant_audit"]["admitted"], false);
    assert_eq!(
        blocked_proposed_doc["warrant_audit"]["violating_premises"],
        serde_json::json!([fixture.a_proposed.to_hex()])
    );

    // Confirm nothing was committed to workspace.
    let inspect_blocked = mcp.call_tool(
        2,
        "mneme_proposal_inspect",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "inspect-blocked-1",
            "scope": "project:cedar",
            "assertion": blocked_proposed_id.to_hex()
        }),
    );
    assert_eq!(inspect_blocked["result"]["isError"], true);

    // 2. Attempting to launder a live RegimeDrifted premise (detected automatically via
    // evaluate_view_envelopes!) as claimed_posture: "accepted" is blocked with exact premise ID.
    let blocked_drifted_id = rid(0xa2);
    let blocked_drifted = mcp.call_tool(
        3,
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "warrant-block-drifted",
            "scope": "project:cedar",
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "key-block-drifted",
            "records": [make_candidate_record(blocked_drifted_id, rev(0xa2), "laundered from drifted")],
            "read_set": [fixture.a_drifted.to_hex()],
            "claimed_posture": "accepted"
        }),
    );
    assert_eq!(
        blocked_drifted["result"]["isError"], true,
        "{blocked_drifted}"
    );
    let blocked_drifted_doc = tool_json(&blocked_drifted);
    assert_eq!(
        blocked_drifted_doc["warrant_audit"]["decision"],
        "downgraded_to_proposed"
    );
    assert_eq!(
        blocked_drifted_doc["warrant_audit"]["drifted_premises"],
        serde_json::json!([fixture.a_drifted.to_hex()])
    );
    assert_eq!(
        blocked_drifted_doc["warrant_audit"]["violating_premises"],
        serde_json::json!([fixture.a_drifted.to_hex()])
    );
    let violations = blocked_drifted_doc["warrant_audit"]["violations"]
        .as_array()
        .expect("violations");
    assert!(violations.iter().any(|v| {
        v["kind"] == "tainted_by_regime_drift" && v["premise"] == fixture.a_drifted.to_hex()
    }));

    // 3. Ungrounded claimed_posture: "accepted" with empty read_set is refused.
    let refused_ungrounded = mcp.call_tool(
        4,
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "warrant-refuse-ungrounded",
            "scope": "project:cedar",
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "key-refuse-ungrounded",
            "records": [make_candidate_record(rid(0xa3), rev(0xa3), "ungrounded")],
            "read_set": [],
            "claimed_posture": "accepted"
        }),
    );
    assert_eq!(refused_ungrounded["result"]["isError"], true);
    let refused_doc = tool_json(&refused_ungrounded);
    assert_eq!(refused_doc["warrant_audit"]["decision"], "refused");

    // 4. Self-citation loop in read_set is refused.
    let self_cite_id = rid(0xa4);
    let refused_self = mcp.call_tool(
        5,
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "warrant-refuse-self",
            "scope": "project:cedar",
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "key-refuse-self",
            "records": [make_candidate_record(self_cite_id, rev(0xa4), "self-cited")],
            "read_set": [self_cite_id.to_hex()],
            "claimed_posture": "unverified_proposal"
        }),
    );
    assert_eq!(refused_self["result"]["isError"], true);
    let refused_self_doc = tool_json(&refused_self);
    assert_eq!(refused_self_doc["warrant_audit"]["decision"], "refused");
    assert_eq!(
        refused_self_doc["warrant_audit"]["violating_premises"],
        serde_json::json!([self_cite_id.to_hex()])
    );

    // 5. Faithfully hedged write (claimed_posture: "unverified_proposal") grounded in
    // Proposed + live RegimeDrifted premises succeeds and remains strictly Proposed!
    let hedged_id = rid(0xa5);
    let hedged_resp = mcp.call_tool(
        6,
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "warrant-hedged-ok",
            "scope": "project:cedar",
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "key-hedged-ok",
            "records": [make_candidate_record(hedged_id, rev(0xa5), "honestly hedged summary")],
            "read_set": [fixture.a_proposed.to_hex(), fixture.a_drifted.to_hex()],
            "claimed_posture": "unverified_proposal"
        }),
    );
    assert_eq!(hedged_resp["result"]["isError"], false, "{hedged_resp}");
    let hedged_doc = tool_json(&hedged_resp);
    assert_eq!(hedged_doc["warrant_audit"]["decision"], "admitted");
    assert_eq!(hedged_doc["warrant_audit"]["admitted"], true);
    assert_eq!(
        hedged_doc["warrant_audit"]["drifted_premises"],
        serde_json::json!([fixture.a_drifted.to_hex()])
    );

    let inspect_hedged = mcp.call_tool(
        7,
        "mneme_proposal_inspect",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "inspect-hedged",
            "scope": "project:cedar",
            "assertion": hedged_id.to_hex()
        }),
    );
    assert_eq!(
        inspect_hedged["result"]["isError"], false,
        "{inspect_hedged}"
    );
    let inspect_text = inspect_hedged["result"]["content"][0]["text"]
        .as_str()
        .expect("inspect text");
    assert!(inspect_text.contains("proposed"));

    // 6. Legacy backward-compatible mneme_record omitting read_set and claimed_posture
    // succeeds with no warrant_audit field attached.
    let after_hedged_rev = {
        let mut new_head = None;
        if let Some(entries) = hedged_doc["value"]["entries"].as_array() {
            for entry in entries {
                if entry["key"]["v"] == "data"
                    && let Some(data_entries) = entry["value"]["entries"].as_array()
                {
                    for data_entry in data_entries {
                        if data_entry["key"]["v"] == "revision"
                            && let Some(fields) = data_entry["value"]["fields"].as_array()
                            && let Some(hex) = fields.first().and_then(|f| f["v"].as_str())
                        {
                            new_head = Some(hex.to_owned());
                        }
                    }
                }
            }
        }
        new_head.expect("new workspace revision after hedged write")
    };
    let legacy_id = rid(0xa6);
    let legacy_resp = mcp.call_tool(
        8,
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "legacy-write-ok",
            "scope": "project:cedar",
            "base_revision": after_hedged_rev,
            "idempotency_key": "key-legacy-ok",
            "records": [make_candidate_record(legacy_id, rev(0xa6), "legacy write")]
        }),
    );
    assert_eq!(legacy_resp["result"]["isError"], false, "{legacy_resp}");
    let legacy_doc = tool_json(&legacy_resp);
    assert!(legacy_doc.get("warrant_audit").is_none());

    assert!(mcp.finish());
}
