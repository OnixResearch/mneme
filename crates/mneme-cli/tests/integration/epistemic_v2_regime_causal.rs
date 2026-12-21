//! End-to-end integration tests for Wave 16 Epistemic Engine 2.0 CLI commands
//! (`regime-status`, `check-bounds`, `causal-audit`) and `examples/causal-identifiability-rules.json`
//! (Cairns #3, #4, #6).
#![allow(clippy::expect_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SCOPE: &str = "project:epistemic";
const STRICT_VIOLATION_EXIT_CODE: i32 = 2;

fn repository_root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("crates dir")?
        .parent()
        .ok_or("repository root")?
        .to_path_buf())
}

fn run_mneme(args: &[&str]) -> Result<Output, Box<dyn std::error::Error>> {
    Ok(Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn init_workspace() -> Result<(tempfile::TempDir, PathBuf, String), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    let root_text = root.to_str().ok_or("utf8 root")?;
    let init = run_mneme(&["workspace", "init", root_text])?;
    assert!(init.status.success(), "{}", stderr_str(&init));
    let parsed: serde_json::Value = serde_json::from_str(&stdout_str(&init))?;
    let rev = parsed["revision"]
        .as_str()
        .ok_or("missing revision")?
        .to_owned();
    Ok((temp, root, rev))
}

fn record_id(seed: u128) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes(seed.to_be_bytes())
}

fn revision_id(seed: u128) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes(seed.to_be_bytes())
}

fn commit_records(
    temp_dir: &Path,
    root: &Path,
    base_revision: &str,
    idempotency_key: &str,
    records: &[mneme_core::RecordEnvelope],
) -> Result<String, Box<dyn std::error::Error>> {
    let encoded_records: Vec<serde_json::Value> = records
        .iter()
        .map(|rec| serde_json::to_value(mneme_core::encode_value(&rec.to_value())))
        .collect::<Result<Vec<_>, _>>()?;
    let command = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_revision,
        "actor": "test-operator",
        "scope": { "class": "project", "local": "epistemic" },
        "idempotencyKey": idempotency_key,
        "records": encoded_records,
        "sourceBlobs": [],
        "publications": [],
        "importCandidates": [],
    });
    let cmd_path = temp_dir.join(format!("{idempotency_key}.json"));
    std::fs::write(&cmd_path, serde_json::to_string_pretty(&command)?)?;
    let out = run_mneme(&[
        "workspace",
        "commit",
        root.to_str().ok_or("utf8 root")?,
        cmd_path.to_str().ok_or("utf8 cmd path")?,
    ])?;
    assert!(out.status.success(), "commit failed: {}", stderr_str(&out));
    let committed: serde_json::Value = serde_json::from_str(&stdout_str(&out))?;
    Ok(committed["revision"]
        .as_str()
        .ok_or("missing committed revision")?
        .to_owned())
}

fn make_entity(id: u128, rev: u128, label: &str) -> mneme_core::RecordEnvelope {
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "epistemic")
        .expect("valid scope");
    mneme_core::RecordEnvelope {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: record_id(id),
        revision_id: revision_id(rev),
        predecessor: None,
        scope,
        recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(1_000), 1),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("variable"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(BTreeMap::new()),
            ),
        ]),
    }
}

fn make_relation(
    id: u128,
    rev: u128,
    rel_type: &str,
    from: u128,
    to: u128,
) -> mneme_core::RecordEnvelope {
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "epistemic")
        .expect("valid scope");
    mneme_core::RecordEnvelope {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: record_id(id),
        revision_id: revision_id(rev),
        predecessor: None,
        scope,
        recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(2_000), 2),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(rel_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::Local {
                    target: record_id(from),
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::Local {
                    target: record_id(to),
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("directed"),
                mneme_core::Value::Boolean(true),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary(BTreeMap::new()),
            ),
        ]),
    }
}

#[test]
fn regime_status_detects_drift_transition_on_world_state_delta()
-> Result<(), Box<dyn std::error::Error>> {
    let (temp, root, base_rev) = init_workspace()?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "epistemic")?;

    let envelope = mneme_datalog::ValidityEnvelope::new(vec![mneme_datalog::RegimePredicate::new(
        "vault_size",
        mneme_datalog::RegimeOp::Lte,
        mneme_datalog::RegimeExpected::single(mneme_datalog::RegimeValue::integer(1_000)),
    )]);

    let hypothesis_entity = make_entity(0x10, 0x11, "SaveP95Hypothesis");
    let verdict_payload = mneme_core::OracleVerdictPayload {
        oracle_kind: "bench-save-p95".to_owned(),
        artifact_digest: format!("blake3:{}", "a".repeat(64)),
        outcome: mneme_core::OracleVerdictOutcome::Verified,
        hypothesis: mneme_core::Reference::Local {
            target: record_id(0x10),
            kind: mneme_core::RecordKind::Entity,
        },
        boundary_conditions: Some(envelope.to_canonical_json()?),
        artifact_sources: Vec::new(),
        receipt: None,
        status: mneme_core::OracleVerdictStatus::Accepted,
    };
    let verdict_record = verdict_payload.to_envelope(
        record_id(0x20),
        revision_id(0x21),
        None,
        scope,
        mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(10_000), 2),
    );
    commit_records(
        temp.path(),
        &root,
        &base_rev,
        "commit-verdict-envelope",
        &[hypothesis_entity, verdict_record],
    )?;

    let world_state_path = temp.path().join("world_state.json");
    let mut initial_ws = BTreeMap::new();
    initial_ws.insert(
        "vault_size".to_owned(),
        mneme_datalog::RegimeValue::integer(500),
    );
    std::fs::write(&world_state_path, serde_json::to_string(&initial_ws)?)?;

    // 1. Under vault_size = 500, envelope is Current and --strict exits 0.
    let ok_out = run_mneme(&[
        "memory",
        "regime-status",
        "--root",
        root.to_str().ok_or("utf8 root")?,
        "--scope",
        SCOPE,
        "--world-state-json",
        world_state_path.to_str().ok_or("utf8 ws path")?,
        "--strict",
    ])?;
    assert!(
        ok_out.status.success(),
        "expected exit 0, got {:?}: {}",
        ok_out.status.code(),
        stderr_str(&ok_out)
    );
    let ok_json: serde_json::Value = serde_json::from_str(&stdout_str(&ok_out))?;
    assert_eq!(ok_json["summary"]["total"], 1);
    assert_eq!(ok_json["summary"]["current"], 1);
    assert_eq!(ok_json["summary"]["drifted"], 0);
    assert_eq!(ok_json["records"][0]["status"]["status"], "current");

    // 2. Apply O(Delta) update crossing threshold (vault_size: 500 -> 5000).
    let delta_path = temp.path().join("delta.json");
    let mut delta: BTreeMap<String, Option<mneme_datalog::RegimeValue>> = BTreeMap::new();
    delta.insert(
        "vault_size".to_owned(),
        Some(mneme_datalog::RegimeValue::integer(5_000)),
    );
    std::fs::write(&delta_path, serde_json::to_string(&delta)?)?;

    let drifted_out = run_mneme(&[
        "memory",
        "regime-status",
        "--root",
        root.to_str().ok_or("utf8 root")?,
        "--scope",
        SCOPE,
        "--world-state-json",
        world_state_path.to_str().ok_or("utf8 ws path")?,
        "--delta-json",
        delta_path.to_str().ok_or("utf8 delta path")?,
        "--strict",
    ])?;
    assert_eq!(
        drifted_out.status.code(),
        Some(STRICT_VIOLATION_EXIT_CODE),
        "expected strict exit code 2: {}",
        stderr_str(&drifted_out)
    );
    let drifted_json: serde_json::Value = serde_json::from_str(&stdout_str(&drifted_out))?;
    assert_eq!(drifted_json["summary"]["drifted"], 1);
    assert_eq!(drifted_json["summary"]["lastEvaluatedCount"], 1);
    assert_eq!(
        drifted_json["transitions"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(
        drifted_json["transitions"][0]["previous"]["status"],
        "current"
    );
    assert_eq!(
        drifted_json["transitions"][0]["current"]["status"],
        "regime_drifted"
    );
    assert_eq!(
        drifted_json["transitions"][0]["current"]["violated"][0]["fact_key"],
        "vault_size"
    );
    Ok(())
}

#[test]
fn check_bounds_detects_cross_unit_violation_and_disjoint_regime_non_conflict()
-> Result<(), Box<dyn std::error::Error>> {
    let (temp, root, _base_rev) = init_workspace()?;

    // Case A: save_p95 <= 50 ms vs 2.502 s cross-unit violation.
    let bounds_a = vec![mneme_datalog::MetricBound {
        record_id: record_id(0x101),
        entity: "mneme-store".to_owned(),
        metric: "save_p95".to_owned(),
        op: mneme_datalog::BoundOp::Le,
        threshold: mneme_datalog::ScaledQuantity::integer(50, "ms"),
        regime: None,
    }];
    let obs_a = vec![mneme_datalog::MetricObservation {
        record_id: record_id(0x102),
        entity: "mneme-store".to_owned(),
        metric: "save_p95".to_owned(),
        observed: mneme_datalog::ScaledQuantity::new(2_502, 3, "s"),
        regime: None,
        from_oracle_verdict: true,
    }];
    let bounds_a_path = temp.path().join("bounds_a.json");
    let obs_a_path = temp.path().join("obs_a.json");
    std::fs::write(&bounds_a_path, serde_json::to_string(&bounds_a)?)?;
    std::fs::write(&obs_a_path, serde_json::to_string(&obs_a)?)?;

    let conflict_out = run_mneme(&[
        "memory",
        "check-bounds",
        "--root",
        root.to_str().ok_or("utf8 root")?,
        "--scope",
        SCOPE,
        "--bounds-json",
        bounds_a_path.to_str().ok_or("utf8 bounds_a")?,
        "--observations-json",
        obs_a_path.to_str().ok_or("utf8 obs_a")?,
        "--strict",
    ])?;
    assert_eq!(
        conflict_out.status.code(),
        Some(STRICT_VIOLATION_EXIT_CODE),
        "expected strict exit code 2: {}",
        stderr_str(&conflict_out)
    );
    let conflict_json: serde_json::Value = serde_json::from_str(&stdout_str(&conflict_out))?;
    assert_eq!(conflict_json["attackCount"], 1);
    assert_eq!(
        conflict_json["attacks"][0]["kind"],
        "rebuts_quantitative_bound"
    );
    assert_eq!(conflict_json["attacks"][0]["metric"], "save_p95");

    // Case B: disjoint regimes (vault_size <= 1000 vs vault_size >= 10000) do NOT conflict.
    let small_regime =
        mneme_datalog::ValidityEnvelope::new(vec![mneme_datalog::RegimePredicate::new(
            "vault_size",
            mneme_datalog::RegimeOp::Lte,
            mneme_datalog::RegimeExpected::single(mneme_datalog::RegimeValue::integer(1_000)),
        )]);
    let large_regime =
        mneme_datalog::ValidityEnvelope::new(vec![mneme_datalog::RegimePredicate::new(
            "vault_size",
            mneme_datalog::RegimeOp::Gte,
            mneme_datalog::RegimeExpected::single(mneme_datalog::RegimeValue::integer(10_000)),
        )]);
    let bounds_b = vec![mneme_datalog::MetricBound {
        record_id: record_id(0x201),
        entity: "mneme-store".to_owned(),
        metric: "save_p95".to_owned(),
        op: mneme_datalog::BoundOp::Le,
        threshold: mneme_datalog::ScaledQuantity::integer(50, "ms"),
        regime: Some(small_regime),
    }];
    let obs_b = vec![mneme_datalog::MetricObservation {
        record_id: record_id(0x202),
        entity: "mneme-store".to_owned(),
        metric: "save_p95".to_owned(),
        observed: mneme_datalog::ScaledQuantity::new(2_502, 3, "s"),
        regime: Some(large_regime),
        from_oracle_verdict: true,
    }];
    let bounds_b_path = temp.path().join("bounds_b.json");
    let obs_b_path = temp.path().join("obs_b.json");
    std::fs::write(&bounds_b_path, serde_json::to_string(&bounds_b)?)?;
    std::fs::write(&obs_b_path, serde_json::to_string(&obs_b)?)?;

    let disjoint_out = run_mneme(&[
        "memory",
        "check-bounds",
        "--root",
        root.to_str().ok_or("utf8 root")?,
        "--scope",
        SCOPE,
        "--bounds-json",
        bounds_b_path.to_str().ok_or("utf8 bounds_b")?,
        "--observations-json",
        obs_b_path.to_str().ok_or("utf8 obs_b")?,
        "--strict",
    ])?;
    assert!(
        disjoint_out.status.success(),
        "expected exit 0 for disjoint regimes, got {:?}: {}",
        disjoint_out.status.code(),
        stderr_str(&disjoint_out)
    );
    let disjoint_json: serde_json::Value = serde_json::from_str(&stdout_str(&disjoint_out))?;
    assert_eq!(disjoint_json["attackCount"], 0);
    Ok(())
}

#[test]
fn causal_audit_simpsons_paradox_and_m_bias_collider() -> Result<(), Box<dyn std::error::Error>> {
    let (temp, root, _base_rev) = init_workspace()?;
    let root_text = root.to_str().ok_or("utf8 root")?;

    // Simpson's paradox: Z -> X, Z -> Y, X -> Y.
    let simpson_path = temp.path().join("simpson.json");
    std::fs::write(
        &simpson_path,
        serde_json::json!({
            "observed": ["X", "Y", "Z"],
            "causes": [["X", "Y"]],
            "confounds": [["Z", "X", "Y"]]
        })
        .to_string(),
    )?;
    let simpson_text = simpson_path.to_str().ok_or("utf8 simpson")?;

    // 1. Unadjusted observational -> Confounded (exit 2 under --strict).
    let conf_out = run_mneme(&[
        "memory",
        "causal-audit",
        "--root",
        root_text,
        "--scope",
        SCOPE,
        "--treatment",
        "X",
        "--outcome",
        "Y",
        "--graph-json",
        simpson_text,
        "--strict",
    ])?;
    assert_eq!(conf_out.status.code(), Some(STRICT_VIOLATION_EXIT_CODE));
    let conf_json: serde_json::Value = serde_json::from_str(&stdout_str(&conf_out))?;
    assert_eq!(conf_json["status"], "confounded");
    assert_eq!(
        conf_json["minimalAdjustmentSets"],
        serde_json::json!([["Z"]])
    );
    assert!(
        conf_json["openBackdoorPaths"]
            .as_array()
            .is_some_and(|paths| !paths.is_empty())
    );

    // 2. Adjusted for Z -> IdentifiedBackdoorAdjusted (exit 0 under --strict).
    let adj_out = run_mneme(&[
        "memory",
        "causal-audit",
        "--root",
        root_text,
        "--scope",
        SCOPE,
        "--treatment",
        "X",
        "--outcome",
        "Y",
        "--adjusted",
        "Z",
        "--graph-json",
        simpson_text,
        "--strict",
    ])?;
    assert!(adj_out.status.success(), "{}", stderr_str(&adj_out));
    let adj_json: serde_json::Value = serde_json::from_str(&stdout_str(&adj_out))?;
    assert_eq!(adj_json["status"], "identified_backdoor_adjusted");
    assert_eq!(adj_json["adjustedSet"], serde_json::json!(["Z"]));

    // 3. Interventional do(X) -> IdentifiedInterventional (exit 0 under --strict).
    let interv_out = run_mneme(&[
        "memory",
        "causal-audit",
        "--root",
        root_text,
        "--scope",
        SCOPE,
        "--treatment",
        "X",
        "--outcome",
        "Y",
        "--interventional",
        "--graph-json",
        simpson_text,
        "--strict",
    ])?;
    assert!(interv_out.status.success(), "{}", stderr_str(&interv_out));
    let interv_json: serde_json::Value = serde_json::from_str(&stdout_str(&interv_out))?;
    assert_eq!(interv_json["status"], "identified_interventional");

    // 4. M-bias collider: U1 -> X, U1 -> M, U2 -> M, U2 -> Y, X -> Y.
    // Adjusting on collider M opens X <- U1 -> M <- U2 -> Y -> SelectionBiased.
    let mbias_path = temp.path().join("mbias.json");
    std::fs::write(
        &mbias_path,
        serde_json::json!({
            "observed": ["X", "Y", "M"],
            "unobserved": ["U1", "U2"],
            "causes": [
                ["U1", "X"],
                ["U1", "M"],
                ["U2", "M"],
                ["U2", "Y"],
                ["X", "Y"]
            ]
        })
        .to_string(),
    )?;
    let mbias_out = run_mneme(&[
        "memory",
        "causal-audit",
        "--root",
        root_text,
        "--scope",
        SCOPE,
        "--treatment",
        "X",
        "--outcome",
        "Y",
        "--adjusted",
        "M",
        "--graph-json",
        mbias_path.to_str().ok_or("utf8 mbias")?,
        "--strict",
    ])?;
    assert_eq!(mbias_out.status.code(), Some(STRICT_VIOLATION_EXIT_CODE));
    let mbias_json: serde_json::Value = serde_json::from_str(&stdout_str(&mbias_out))?;
    assert_eq!(mbias_json["status"], "selection_biased");
    assert_eq!(mbias_json["openedColliders"], serde_json::json!(["M"]));
    Ok(())
}

#[test]
fn causal_identifiability_rules_bundle_validates_and_queries()
-> Result<(), Box<dyn std::error::Error>> {
    let rules_path = repository_root()?.join("examples/causal-identifiability-rules.json");
    let raw = std::fs::read_to_string(&rules_path)?;
    let doc: serde_json::Value = serde_json::from_str(&raw)?;
    let value = mneme_core::decode_value(&doc["value"], &mneme_core::Path::root())?;
    let bundle = mneme_api::parse_bundle(&value, &mneme_core::Path::root())?;
    assert_eq!(bundle.id, "mneme.causal-identifiability");
    assert_eq!(bundle.version, "1");
    assert!(bundle.rules.len() >= 10);

    // Execute the bundle end-to-end against a real workspace via `mneme memory query`.
    let (temp, root, base_rev) = init_workspace()?;
    let records = vec![
        make_entity(0x301, 0x401, "TreatmentX"),
        make_entity(0x302, 0x402, "OutcomeY"),
        make_entity(0x303, 0x403, "ConfounderZ"),
        make_relation(0x311, 0x411, "causes", 0x301, 0x302),
        make_relation(0x312, 0x412, "confounds", 0x303, 0x301),
        make_relation(0x313, 0x413, "confounds", 0x303, 0x302),
    ];
    commit_records(
        temp.path(),
        &root,
        &base_rev,
        "commit-causal-graph",
        &records,
    )?;

    let query_out = run_mneme(&[
        "memory",
        "query",
        root.to_str().ok_or("utf8 root")?,
        "--scope",
        SCOPE,
        "--rules",
        rules_path.to_str().ok_or("utf8 rules")?,
        "--relation",
        "needs_adjustment",
    ])?;
    assert!(query_out.status.success(), "{}", stderr_str(&query_out));
    let query_json: serde_json::Value = serde_json::from_str(&stdout_str(&query_out))?;
    assert_eq!(query_json["status"], "complete");
    assert_eq!(
        query_json["ruleBundle"]["id"],
        "mneme.causal-identifiability"
    );
    assert_eq!(query_json["rows"].as_array().map(Vec::len), Some(1));
    Ok(())
}
