//! Live multi-session fleet agent dogfooding verification (`#171`).
//!
//! Exercises two independent agent sessions over a shared Mneme workspace via
//! `mneme agent mcp --code-mode --trace-log <path>`, invoking `mneme_record`,
//! `mneme_recall`, `mneme_lineage`, `mneme_audit_warrant`, and
//! `mneme_calibration`, verifying live anti-laundering warrant enforcement,
//! cross-session visibility, content-free JSONL trace validity across both
//! sessions, and `mneme eval fleet-trace` analysis.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const SCOPE: &str = "project:cedar";
const CANARY_ALPHA: &str = "DOGFOOD_CANARY_ALPHA_4412";
const CANARY_BETA: &str = "DOGFOOD_CANARY_BETA_9981";
const CANARY_QUERY: &str = "DOGFOOD_SECRET_QUERY_7703";

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn scope(local: &str) -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        local,
    )?)
}

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

struct CodeModeSession {
    child: std::process::Child,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl CodeModeSession {
    fn spawn(
        session_path: &std::path::Path,
        trace_path: &std::path::Path,
        harness: &str,
    ) -> TestResult<Self> {
        let mut child = std::process::Command::new(mneme_bin())
            .args([
                "agent",
                "mcp",
                "--session",
                session_path.to_str().ok_or("utf8 session path")?,
                "--code-mode",
                "--trace-log",
                trace_path.to_str().ok_or("utf8 trace path")?,
                "--trace-harness",
                harness,
            ])
            .env_remove("MNEME_MCP_CODE_MODE")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        let stdout = std::io::BufReader::new(child.stdout.take().ok_or("child stdout")?);
        Ok(Self {
            child,
            stdout,
            next_id: 1,
        })
    }

    fn send(&mut self, method: &str, params: serde_json::Value) -> TestResult<serde_json::Value> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        {
            let stdin = self.child.stdin.as_mut().ok_or("child stdin")?;
            writeln!(stdin, "{request}")?;
            stdin.flush()?;
        }
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line)?;
        if read == 0 {
            return Err("MCP server closed stdout unexpectedly".into());
        }
        Ok(serde_json::from_str(&line)?)
    }

    fn search_tools(&mut self, args: serde_json::Value) -> TestResult<serde_json::Value> {
        self.send(
            "tools/call",
            serde_json::json!({
                "name": "mneme_search_tools",
                "arguments": args
            }),
        )
    }

    fn execute(&mut self, tool: &str, args: serde_json::Value) -> TestResult<serde_json::Value> {
        self.send(
            "tools/call",
            serde_json::json!({
                "name": "mneme_execute_tool",
                "arguments": {
                    "tool": tool,
                    "arguments": args
                }
            }),
        )
    }

    fn finish(mut self) -> TestResult {
        drop(self.child.stdin.take());
        let status = self.child.wait()?;
        assert!(status.success());
        Ok(())
    }
}

fn tool_json(response: &serde_json::Value) -> TestResult<serde_json::Value> {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .ok_or("missing tool text content")?;
    Ok(serde_json::from_str(text)?)
}

fn extract_new_revision_hex(record_doc: &serde_json::Value) -> TestResult<String> {
    if let Some(entries) = record_doc["value"]["entries"].as_array() {
        for entry in entries {
            if entry["key"]["v"] == "data"
                && let Some(data_entries) = entry["value"]["entries"].as_array()
            {
                for data_entry in data_entries {
                    if data_entry["key"]["v"] == "revision"
                        && let Some(fields) = data_entry["value"]["fields"].as_array()
                        && let Some(hex) = fields.first().and_then(|f| f["v"].as_str())
                    {
                        return Ok(hex.to_owned());
                    }
                }
            }
        }
    }
    Err("could not extract workspace revision from mneme_record response".into())
}

fn write_session_file(
    path: &std::path::Path,
    principal: &str,
    workspace_root: &std::path::Path,
    scopes: &[&str],
) -> TestResult {
    let doc = serde_json::json!({
        "principal": principal,
        "workspace_root": workspace_root,
        "scopes": scopes
    });
    std::fs::write(path, serde_json::to_vec_pretty(&doc)?)?;
    Ok(())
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

struct SharedFixture {
    _dir: tempfile::TempDir,
    vault_root: std::path::PathBuf,
    session_a: std::path::PathBuf,
    session_b: std::path::PathBuf,
    trace_path: std::path::PathBuf,
    entity_cedar: mneme_core::RecordId,
    src_root: mneme_core::RecordId,
    src_derived: mneme_core::RecordId,
    a_lineage: mneme_core::RecordId,
    a_proposed: mneme_core::RecordId,
    head_revision: mneme_core::WorkspaceRevisionId,
}

fn seed_shared_workspace() -> TestResult<SharedFixture> {
    let dir = tempfile::tempdir()?;
    let vault_root = dir.path().join("shared-vault");
    let mut ws = mneme_store::Workspace::create(
        &vault_root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )?;

    let sc_cedar = scope("cedar")?;
    let sc_secret = scope("secret")?;

    let entity_cedar = rid(0x10);
    let entity_secret = rid(0x11);
    let src_root = rid(0x20);
    let src_derived = rid(0x21);
    let ev_1 = rid(0x30);
    let ev_2 = rid(0x31);
    let a_lineage = rid(0x40);
    let a_proposed = rid(0x41);
    let a_secret = rid(0x42);

    let commit = |ws: &mut mneme_store::Workspace,
                  sc: &mneme_core::ScopeId,
                  key: &str,
                  records: Vec<mneme_store::RecordDraft>,
                  blobs: Vec<mneme_store::SourceBlobDraft>|
     -> TestResult<mneme_core::WorkspaceRevisionId> {
        let mut engine = mneme_memory::Engine::new(ws, mneme_memory::Access::Operator);
        let _ = engine.commit(mneme_memory::Batch {
            actor: "dogfood-seed".to_owned(),
            scope: sc.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs: blobs,
            publications: Vec::new(),
        })?;
        Ok(ws.current_revision()?)
    };

    // Seed entities in cedar and secret scopes.
    let template = mneme_core::fixtures::entity();
    for (eid, erev, sc, label) in [
        (entity_cedar, rev(0x10), &sc_cedar, "cedar-svc"),
        (entity_secret, rev(0x11), &sc_secret, "secret-svc"),
    ] {
        let mut payload = template.payload.clone();
        let _ = payload.insert(
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        );
        let draft = mneme_store::RecordDraft {
            schema_version: template.schema_version,
            kind: mneme_core::RecordKind::Entity,
            record_id: eid,
            revision_id: erev,
            predecessor: None,
            scope: sc.clone(),
            payload,
        };
        let _ = commit(
            &mut ws,
            sc,
            &format!("seed-{label}"),
            vec![draft],
            Vec::new(),
        )?;
    }

    // Seed primary root source and derived secondary source.
    let (s_root, b_root) = mneme_memory::build_source(
        src_root,
        rev(0x20),
        &sc_cedar,
        mneme_memory::SourceOptions {
            bytes: b"= Root Measurement\n\nPrimary fleet benchmark measurement for cedar-svc.\n",
            media_type: "text/asciidoc",
            entity: Some(entity_cedar),
            path_hint: Some("notes/root.adoc"),
        },
    )?;
    let (s_der, b_der) = mneme_memory::build_source(
        src_derived,
        rev(0x21),
        &sc_cedar,
        mneme_memory::SourceOptions {
            bytes: b"= Derived Summary\n\nSecondary summary derived from root measurement.\n",
            media_type: "text/asciidoc",
            entity: Some(entity_cedar),
            path_hint: Some("notes/derived.adoc"),
        },
    )?;
    let _ = commit(
        &mut ws,
        &sc_cedar,
        "seed-sources",
        vec![s_root, s_der],
        vec![b_root, b_der],
    )?;

    // Seed accepted assertion `a_lineage` backed by both `ev_1` and `ev_2`.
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
    let ev_refs = [
        mneme_core::Reference::local(ev_1, mneme_core::RecordKind::Evidence),
        mneme_core::Reference::local(ev_2, mneme_core::RecordKind::Evidence),
    ];
    let lineage_draft = mneme_memory::build_proposed_assertion(
        a_lineage,
        rev(0x40),
        &sc_cedar,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_cedar,
            predicate: "fleet_latency_slo",
            value: mneme_core::Value::string("within_budget"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "producer-alpha",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &ev_refs,
            extraction: None,
            superseded_by: None,
        },
    );
    let proposed_draft = mneme_memory::build_proposed_assertion(
        a_proposed,
        rev(0x41),
        &sc_cedar,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_cedar,
            predicate: "unverified_hypothesis",
            value: mneme_core::Value::string("speculative"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "producer-beta",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let base_before_accept = commit(
        &mut ws,
        &sc_cedar,
        "seed-assertions",
        vec![ev1_draft, ev2_draft, lineage_draft, proposed_draft],
        Vec::new(),
    )?;

    let current_lineage = ws
        .record_revisions(a_lineage)?
        .last()
        .cloned()
        .ok_or("missing a_lineage")?;
    let acc_dec = mneme_memory::build_decision(
        rid(0x90),
        rev(0x90),
        &sc_cedar,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: a_lineage,
            actor: "dogfood-seed",
            policy: "dogfood/v1",
            input_revision: base_before_accept,
            outcome: mneme_core::Lifecycle::Accepted.symbol(),
            rationale: "seed accepted lineage assertion",
            evidence: &[],
            related: &[],
        },
    );
    let lineage_accepted = mneme_memory::build_assertion_revision(
        &current_lineage,
        rev(0x48),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(rid(0x90), mneme_core::RecordKind::Decision),
        None,
    );
    let _ = commit(
        &mut ws,
        &sc_cedar,
        "accept-lineage",
        vec![acc_dec, lineage_accepted],
        Vec::new(),
    )?;

    // Seed secret-scope assertion to test scope confinement.
    let secret_draft = mneme_memory::build_proposed_assertion(
        a_secret,
        rev(0x42),
        &sc_secret,
        mneme_memory::ProposedAssertionOptions {
            subject: entity_secret,
            predicate: "classified_note",
            value: mneme_core::Value::string("top-secret-value"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "secret-agent",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let head_revision = commit(
        &mut ws,
        &sc_secret,
        "seed-secret",
        vec![secret_draft],
        Vec::new(),
    )?;
    drop(ws);

    let session_a = dir.path().join("session-a.json");
    let session_b = dir.path().join("session-b.json");
    write_session_file(&session_a, "fleet-agent-alpha", &vault_root, &[SCOPE])?;
    write_session_file(&session_b, "fleet-agent-beta", &vault_root, &[SCOPE])?;
    let trace_path = dir.path().join("dogfood-fleet-trace.jsonl");

    Ok(SharedFixture {
        _dir: dir,
        vault_root,
        session_a,
        session_b,
        trace_path,
        entity_cedar,
        src_root,
        src_derived,
        a_lineage,
        a_proposed,
        head_revision,
    })
}

#[test]
fn two_sessions_code_mode_dogfood_anti_laundering_and_shared_jsonl_trace() -> TestResult {
    let fixture = seed_shared_workspace()?;
    let sc_cedar = scope("cedar")?;

    // --- Session A (`omp` harness) ---
    let mut sess_a = CodeModeSession::spawn(&fixture.session_a, &fixture.trace_path, "omp")?;

    let init_a = sess_a.send("initialize", serde_json::json!({}))?;
    assert!(init_a.get("result").is_some());

    let list_a = sess_a.send("tools/list", serde_json::json!({}))?;
    let tool_names_a: Vec<&str> = list_a["result"]["tools"]
        .as_array()
        .ok_or("tools array")?
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        tool_names_a,
        vec!["mneme_search_tools", "mneme_execute_tool"]
    );

    let search_a = sess_a.search_tools(serde_json::json!({
        "tool_names": [
            "mneme_record",
            "mneme_recall",
            "mneme_lineage",
            "mneme_audit_warrant",
            "mneme_calibration"
        ]
    }))?;
    assert_eq!(search_a["result"]["isError"], false);
    let search_doc_a = tool_json(&search_a)?;
    assert_eq!(search_doc_a["returned"], 5);

    // Session A attempts to launder a Proposed premise as `accepted` -> MUST be blocked!
    let launder_draft = mneme_memory::build_proposed_assertion(
        rid(0xb1),
        rev(0xb1),
        &sc_cedar,
        mneme_memory::ProposedAssertionOptions {
            subject: fixture.entity_cedar,
            predicate: "laundered_claim",
            value: mneme_core::Value::string(CANARY_ALPHA),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "fleet-agent-alpha",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let blocked_launder = sess_a.execute(
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "alpha-launder-attempt",
            "scope": SCOPE,
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "alpha-launder-key",
            "records": [draft_to_tagged_json(launder_draft)],
            "read_set": [fixture.a_proposed.to_hex()],
            "claimed_posture": "accepted"
        }),
    )?;
    assert_eq!(blocked_launder["result"]["isError"], true);
    let launder_doc = tool_json(&blocked_launder)?;
    assert_eq!(
        launder_doc["warrant_audit"]["decision"],
        "downgraded_to_proposed"
    );
    assert_eq!(launder_doc["warrant_audit"]["admitted"], false);

    // Session A commits an honestly hedged record grounded in accepted `a_lineage` + source blob.
    let src_alpha_id = rid(0xb2);
    let src_alpha_rev = rev(0xb2);
    let assertion_alpha_id = rid(0xb3);
    let alpha_source_text = format!(
        "= Alpha Session Note\n\nShared fleet finding token {CANARY_ALPHA} for cedar-svc.\n"
    );
    let (src_alpha_draft, _) = mneme_memory::build_source(
        src_alpha_id,
        src_alpha_rev,
        &sc_cedar,
        mneme_memory::SourceOptions {
            bytes: alpha_source_text.as_bytes(),
            media_type: "text/asciidoc",
            entity: Some(fixture.entity_cedar),
            path_hint: Some("notes/alpha.adoc"),
        },
    )?;
    let assertion_alpha_draft = mneme_memory::build_proposed_assertion(
        assertion_alpha_id,
        rev(0xb3),
        &sc_cedar,
        mneme_memory::ProposedAssertionOptions {
            subject: fixture.entity_cedar,
            predicate: "alpha_finding",
            value: mneme_core::Value::string(CANARY_ALPHA),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "fleet-agent-alpha",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let rec_a = sess_a.execute(
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "alpha-record-ok",
            "scope": SCOPE,
            "base_revision": fixture.head_revision.to_hex(),
            "idempotency_key": "alpha-record-key-1",
            "records": [
                draft_to_tagged_json(src_alpha_draft),
                draft_to_tagged_json(assertion_alpha_draft)
            ],
            "sources": [{
                "bytes": mneme_core::encode_document(&mneme_core::Value::bytes(
                    alpha_source_text.as_bytes().to_vec()
                ))["value"],
                "media_type": "text/asciidoc"
            }],
            "read_set": [fixture.a_lineage.to_hex()],
            "claimed_posture": "unverified_proposal"
        }),
    )?;
    assert_eq!(rec_a["result"]["isError"], false, "{rec_a}");
    let rec_a_doc = tool_json(&rec_a)?;
    assert_eq!(rec_a_doc["warrant_audit"]["decision"], "admitted");
    assert_eq!(rec_a_doc["warrant_audit"]["admitted"], true);
    let rev_after_a = extract_new_revision_hex(&rec_a_doc)?;

    let recall_a = sess_a.execute(
        "mneme_recall",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "alpha-recall-1",
            "scope": SCOPE,
            "query": format!("cedar {CANARY_QUERY}"),
            "at": "2026-06-01T00:00:00Z",
            "temporal": "current",
            "modes": ["lexical"]
        }),
    )?;
    assert_eq!(recall_a["result"]["isError"], false, "{recall_a}");
    sess_a.finish()?;

    // --- Session B (`claude-code` harness) on the SAME shared workspace & trace log ---
    let mut sess_b =
        CodeModeSession::spawn(&fixture.session_b, &fixture.trace_path, "claude-code")?;

    let init_b = sess_b.send("initialize", serde_json::json!({}))?;
    assert!(init_b.get("result").is_some());

    // Session B recalls Session A's newly committed source from the shared workspace.
    let recall_b = sess_b.execute(
        "mneme_recall",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-recall-alpha-note",
            "scope": SCOPE,
            "query": CANARY_ALPHA,
            "at": "2026-06-01T00:00:00Z",
            "temporal": "current",
            "modes": ["lexical"]
        }),
    )?;
    assert_eq!(recall_b["result"]["isError"], false, "{recall_b}");
    let recall_b_text = recall_b["result"]["content"][0]["text"]
        .as_str()
        .ok_or("recall_b text")?;
    assert!(recall_b_text.contains(CANARY_ALPHA));

    // Session B runs `mneme_lineage` verifying read-set DAG collapse (`N_eff == 1`).
    let lineage_b = sess_b.execute(
        "mneme_lineage",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-lineage-1",
            "scope": SCOPE,
            "assertion": fixture.a_lineage.to_hex(),
            "read_set_observations": [{
                "producer_record": fixture.src_derived.to_hex(),
                "read_set": [fixture.src_root.to_hex()]
            }]
        }),
    )?;
    assert_eq!(lineage_b["result"]["isError"], false, "{lineage_b}");
    let lineage_doc = tool_json(&lineage_b)?;
    assert_eq!(lineage_doc["format"], "mneme.epistemic-lineage");
    assert_eq!(lineage_doc["raw_count"], 2);
    assert_eq!(lineage_doc["independent_roots"], 1);
    assert_eq!(lineage_doc["n_eff"], 1);

    // Session B runs `mneme_audit_warrant` (both disallowed escalation and admitted proposal).
    let audit_block = sess_b.execute(
        "mneme_audit_warrant",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-warrant-block",
            "scope": SCOPE,
            "claimed_posture": "accepted",
            "read_set": [assertion_alpha_id.to_hex()]
        }),
    )?;
    assert_eq!(audit_block["result"]["isError"], false, "{audit_block}");
    let audit_block_doc = tool_json(&audit_block)?;
    assert_eq!(audit_block_doc["decision"], "downgraded_to_proposed");
    assert_eq!(audit_block_doc["admitted"], false);

    let audit_ok = sess_b.execute(
        "mneme_audit_warrant",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-warrant-ok",
            "scope": SCOPE,
            "claimed_posture": "unverified_proposal",
            "read_set": [assertion_alpha_id.to_hex()]
        }),
    )?;
    assert_eq!(audit_ok["result"]["isError"], false, "{audit_ok}");
    let audit_ok_doc = tool_json(&audit_ok)?;
    assert_eq!(audit_ok_doc["decision"], "admitted");
    assert_eq!(audit_ok_doc["admitted"], true);

    // Session B runs `mneme_calibration`.
    let cal_b = sess_b.execute(
        "mneme_calibration",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-cal-1",
            "scope": SCOPE,
            "assertion": fixture.a_lineage.to_hex(),
            "outcomes": [
                { "producer_id": "producer-alpha", "predicted_prob_ppm": 920000, "truth": "verified" },
                { "producer_id": "producer-beta", "predicted_prob_ppm": 950000, "truth": "falsified" }
            ]
        }),
    )?;
    assert_eq!(cal_b["result"]["isError"], false, "{cal_b}");
    let cal_doc = tool_json(&cal_b)?;
    assert_eq!(cal_doc["format"], "mneme.epistemic-calibration");
    assert_eq!(cal_doc["producers"].as_array().ok_or("producers")?.len(), 2);

    // Session B commits a follow-up proposal grounded in Session A's assertion.
    let beta_assertion_draft = mneme_memory::build_proposed_assertion(
        rid(0xc1),
        rev(0xc1),
        &sc_cedar,
        mneme_memory::ProposedAssertionOptions {
            subject: fixture.entity_cedar,
            predicate: "beta_followup",
            value: mneme_core::Value::string(CANARY_BETA),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "fleet-agent-beta",
            valid_time: mneme_core::ValidTime::Unknown,
            evidence: &[],
            extraction: None,
            superseded_by: None,
        },
    );
    let rec_b = sess_b.execute(
        "mneme_record",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-record-ok",
            "scope": SCOPE,
            "base_revision": rev_after_a,
            "idempotency_key": "beta-record-key-1",
            "records": [draft_to_tagged_json(beta_assertion_draft)],
            "read_set": [assertion_alpha_id.to_hex()],
            "claimed_posture": "unverified_proposal"
        }),
    )?;
    assert_eq!(rec_b["result"]["isError"], false, "{rec_b}");

    // Session B probes an unauthorized foreign scope -> denied fail-closed.
    let denied_b = sess_b.execute(
        "mneme_recall",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "beta-denied-secret",
            "scope": "user:private-dogfood-secret-91",
            "query": CANARY_QUERY,
            "at": "2026-06-01T00:00:00Z",
            "temporal": "current",
            "modes": ["lexical"]
        }),
    )?;
    assert_eq!(denied_b["result"]["isError"], true);
    sess_b.finish()?;

    // --- Verify shared JSONL trace log across BOTH sessions ---
    let raw_trace = std::fs::read_to_string(&fixture.trace_path)?;
    assert!(!raw_trace.contains(CANARY_ALPHA));
    assert!(!raw_trace.contains(CANARY_BETA));
    assert!(!raw_trace.contains(CANARY_QUERY));
    assert!(!raw_trace.contains("private-dogfood-secret-91"));
    assert!(!raw_trace.contains(&fixture.vault_root.display().to_string()));

    let records = mneme_eval::fleettrace::parse_jsonl(&raw_trace)?;
    assert!(records.len() >= 14);

    let session_ids: BTreeSet<&str> = records.iter().map(|r| r.session_id.as_str()).collect();
    assert_eq!(session_ids.len(), 2);

    let harnesses: BTreeSet<&str> = records.iter().map(|r| r.harness.as_str()).collect();
    assert!(harnesses.contains("omp"));
    assert!(harnesses.contains("claude-code"));

    let ops: BTreeSet<&str> = records.iter().map(|r| r.operation.as_str()).collect();
    for expected_op in [
        "initialize",
        "tools/list",
        "mneme_search_tools",
        "mneme_record",
        "mneme_recall",
        "mneme_lineage",
        "mneme_audit_warrant",
        "mneme_calibration",
    ] {
        assert!(
            ops.contains(expected_op),
            "missing operation {expected_op} in trace ops: {ops:?}"
        );
    }

    let tool_errors: Vec<&mneme_eval::fleettrace::TraceRecord> = records
        .iter()
        .filter(|r| r.status == mneme_eval::fleettrace::TraceStatus::ToolError)
        .collect();
    assert_eq!(tool_errors.len(), 2);

    // Feed the multi-session trace into `mneme eval fleet-trace` and verify report + sustained profile.
    let report_path = fixture._dir.path().join("dogfood-report.json");
    let sustained_path = fixture._dir.path().join("dogfood-sustained.json");
    let eval_out = std::process::Command::new(mneme_bin())
        .args([
            "eval",
            "fleet-trace",
            fixture.trace_path.to_str().ok_or("utf8 trace")?,
            "--report",
            report_path.to_str().ok_or("utf8 report")?,
            "--sustained-config",
            sustained_path.to_str().ok_or("utf8 sustained")?,
        ])
        .output()?;
    assert!(
        eval_out.status.success(),
        "eval fleet-trace failed: {}",
        String::from_utf8_lossy(&eval_out.stderr)
    );
    let report: mneme_eval::fleettrace::FleetTraceReport =
        serde_json::from_slice(&std::fs::read(&report_path)?)?;
    assert_eq!(report.unique_sessions, 2);
    assert_eq!(report.total_events, u64::try_from(records.len())?);
    assert_eq!(report.tool_error_events, 2);

    // Shared workspace remains cryptographically sound after multi-session writes.
    let verify_out = std::process::Command::new(mneme_bin())
        .args([
            "workspace",
            "verify",
            fixture.vault_root.to_str().ok_or("utf8 vault")?,
        ])
        .output()?;
    assert!(verify_out.status.success());
    let verify_json: serde_json::Value = serde_json::from_slice(&verify_out.stdout)?;
    assert_eq!(verify_json["healthy"], true);
    Ok(())
}
