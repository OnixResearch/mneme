//! End-to-end CLI and library tests for Mneme's bounded Global-Workspace
//! retrieval and provisional-consolidation interface (`OnixResearch/mneme#83`).
#![allow(clippy::expect_used, clippy::unwrap_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

fn run_mneme(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn init_workspace(root: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let init = run_mneme(&["workspace", "init", root.to_str().ok_or("utf8 root")?])?;
    assert!(
        init.status.success(),
        "workspace init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    Ok(())
}

fn write_proposal_file(
    dir: &std::path::Path,
    filename: &str,
    payload: &serde_json::Value,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let path = dir.join(filename);
    std::fs::write(&path, serde_json::to_vec_pretty(payload)?)?;
    Ok(path)
}

struct Action(&'static str);

fn propose_via_cli(
    root: &std::path::Path,
    proposal_path: &std::path::Path,
    at: &str,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let out = run_mneme(&[
        "memory",
        "propose-consolidation",
        root.to_str().ok_or("utf8 root")?,
        "--input",
        proposal_path.to_str().ok_or("utf8 path")?,
        "--at",
        at,
    ])?;
    assert!(
        out.status.success(),
        "propose-consolidation failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !out.stdout.is_empty(),
        "propose-consolidation emits a receipt"
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

fn review_via_cli(
    root: &std::path::Path,
    proposal_id: &str,
    action: Action,
    at: impl AsRef<str>,
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let at = at.as_ref();
    run_mneme(&[
        "memory",
        "review-consolidation",
        root.to_str().ok_or("utf8 root")?,
        "--proposal",
        proposal_id,
        "--action",
        action.0,
        "--at",
        at,
    ])
}

#[test]
fn provisional_proposal_never_auto_promotes_and_completes_explicit_lifecycle()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;

    let at = "2026-11-24T18:00:00Z";
    let proposal_file = write_proposal_file(
        dir.path(),
        "proposal-1.json",
        &serde_json::json!({
            "source_digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
            "session_id": "fast-loop-sess-01",
            "surprise_score": 0.91,
            "claim_text": "Service alpha requires TLS 1.3 on port 8443",
            "scope": "project:demo",
            "evidence_refs": ["episode-7/step-3", "obs-digest-1111"],
            "subject": "service-alpha",
            "predicate": "tls-policy"
        }),
    )?;

    let receipt = propose_via_cli(&root, &proposal_file, at)?;
    assert_eq!(
        receipt["schema"],
        "mneme.provisional-consolidation-receipt.v1"
    );
    assert_eq!(receipt["status"], "provisional");
    assert_eq!(receipt["lifecycle"], "proposed");
    assert_eq!(receipt["promoted"], false);
    assert_eq!(receipt["replayed"], false);
    let proposal_id = receipt["proposal_id"].as_str().expect("proposal_id");
    let source_id = receipt["source_id"].as_str().expect("source_id");

    // Re-submitting the exact same proposal replays idempotently.
    let replayed = propose_via_cli(&root, &proposal_file, at)?;
    assert_eq!(replayed["proposal_id"], proposal_id);
    assert_eq!(replayed["replayed"], true);
    assert_eq!(replayed["promoted"], false);

    // Before explicit promotion, workspace-query MUST NOT return the provisional claim.
    let before = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "TLS port 8443",
        "--scope",
        "project:demo",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "4",
        "--max-bytes",
        "4096",
    ])?;
    assert!(
        before.status.success(),
        "workspace-query before promote failed: {}",
        String::from_utf8_lossy(&before.stderr)
    );
    let before_json: serde_json::Value = serde_json::from_slice(&before.stdout).expect("json");
    assert_eq!(
        before_json["schema"],
        mneme_cli::globalworkspace::GLOBAL_WORKSPACE_BUNDLE_SCHEMA
    );
    assert_eq!(before_json["items"].as_array().expect("items").len(), 0);
    assert_eq!(before_json["epistemic_summary"]["provisional_excluded"], 1);

    // Validate is read-only and confirms promotability.
    let validated = review_via_cli(
        &root,
        proposal_id,
        Action("validate"),
        "2026-11-24T18:05:00Z",
    )?;
    assert!(
        validated.status.success(),
        "validate failed: {}",
        String::from_utf8_lossy(&validated.stderr)
    );
    let val_json: serde_json::Value = serde_json::from_slice(&validated.stdout).expect("json");
    assert_eq!(val_json["schema"], "mneme.consolidation-review-receipt.v1");
    assert_eq!(val_json["action"], "validate");
    assert_eq!(val_json["valid"], true);
    assert_eq!(val_json["promotable"], true);
    assert_eq!(val_json["mutated"], false);
    assert_eq!(val_json["has_conflicts"], false);

    // Explicit promote transitions proposal into an accepted belief.
    let promoted = review_via_cli(
        &root,
        proposal_id,
        Action("promote"),
        "2026-11-24T18:05:00Z",
    )?;
    assert!(
        promoted.status.success(),
        "promote failed: {}",
        String::from_utf8_lossy(&promoted.stderr)
    );
    let prom_json: serde_json::Value = serde_json::from_slice(&promoted.stdout).expect("json");
    assert_eq!(prom_json["action"], "promote");
    assert_eq!(prom_json["status"], "promoted");
    assert_eq!(prom_json["lifecycle"], "accepted");
    assert_eq!(prom_json["mutated"], true);
    assert!(prom_json["decision_id"].as_str().is_some());

    // After explicit promotion, workspace-query returns the attributed active claim.
    let after = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "TLS port 8443",
        "--scope",
        "project:demo",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "4",
        "--max-bytes",
        "4096",
    ])?;
    assert!(
        after.status.success(),
        "workspace-query after promote failed: {}",
        String::from_utf8_lossy(&after.stderr)
    );
    let after_json: serde_json::Value = serde_json::from_slice(&after.stdout).expect("json");
    let items = after_json["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["claim_id"], proposal_id);
    assert_eq!(items[0]["scope"], "project:demo");
    assert!(items[0]["timestamp"].as_str().is_some());
    assert_eq!(items[0]["source_refs"][0]["source_id"], source_id);
    assert_eq!(
        items[0]["conflict_flags"]
            .as_array()
            .expect("conflicts")
            .len(),
        0
    );
    assert_eq!(
        items[0]["recent_retraction_flags"]
            .as_array()
            .expect("retractions")
            .len(),
        0
    );
    Ok(())
}

#[test]
fn rejected_provisional_proposal_cannot_be_promoted_and_never_leaks()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let at = "2026-11-24T18:00:00Z";

    let file_a = write_proposal_file(
        dir.path(),
        "reject-a.json",
        &serde_json::json!({
            "source_digest": "digest-reject-a",
            "session_id": "sess-reject",
            "surprise_score": 0.72,
            "claim_text": "Deprecated token secret-alpha-999 should be cached",
            "scope": "project:sec",
            "evidence_refs": ["run-9/step-1"],
            "subject": "cache-policy",
            "predicate": "token-rule"
        }),
    )?;
    let file_b = write_proposal_file(
        dir.path(),
        "accept-b.json",
        &serde_json::json!({
            "source_digest": "digest-accept-b",
            "session_id": "sess-reject",
            "surprise_score": 0.85,
            "claim_text": "Auth tokens must never be cached on disk",
            "scope": "project:sec",
            "evidence_refs": ["run-9/step-2"],
            "subject": "cache-policy",
            "predicate": "token-rule"
        }),
    )?;

    let prop_a = propose_via_cli(&root, &file_a, at)?;
    let prop_b = propose_via_cli(&root, &file_b, at)?;
    let id_a = prop_a["proposal_id"].as_str().expect("id_a");
    let id_b = prop_b["proposal_id"].as_str().expect("id_b");

    // Reject A.
    let rejected = review_via_cli(&root, id_a, Action("reject"), "2026-11-24T18:02:00Z")?;
    assert!(
        rejected.status.success(),
        "reject failed: {}",
        String::from_utf8_lossy(&rejected.stderr)
    );
    let rej_json: serde_json::Value = serde_json::from_slice(&rejected.stdout).expect("json");
    assert_eq!(rej_json["status"], "rejected");
    assert_eq!(rej_json["lifecycle"], "retracted");

    // Attempting to promote rejected proposal A MUST fail.
    let promote_rejected = review_via_cli(&root, id_a, Action("promote"), "2026-11-24T18:03:00Z")?;
    assert!(!promote_rejected.status.success());

    // Promote B.
    let promoted_b = review_via_cli(&root, id_b, Action("promote"), "2026-11-24T18:03:00Z")?;
    assert!(promoted_b.status.success());

    // Query workspace: only B returned, zero text from A leaked, and B carries a
    // metadata-only recent_retraction_flag referencing the rejected sibling on the same subject/predicate.
    let queried = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "token cached",
        "--scope",
        "project:sec",
        "--at",
        "2026-11-24T18:05:00Z",
    ])?;
    assert!(queried.status.success());
    let stdout_text = String::from_utf8(queried.stdout).expect("utf8");
    assert!(!stdout_text.contains("secret-alpha-999"));
    let bundle: serde_json::Value = serde_json::from_str(&stdout_text).expect("json");
    let items = bundle["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["claim_id"], id_b);
    assert_eq!(
        bundle["epistemic_summary"]["retracted_or_superseded_excluded"],
        1
    );
    let retractions = items[0]["recent_retraction_flags"]
        .as_array()
        .expect("retractions");
    assert_eq!(retractions.len(), 1);
    assert_eq!(retractions[0]["kind"], "related_claim_retracted");
    assert_eq!(retractions[0]["retracted_claim_id"], id_a);
    Ok(())
}

#[test]
fn conflict_flags_and_selective_post_promote_source_retraction_preserve_unrelated_claims()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let at = "2026-11-24T18:00:00Z";

    let c1_file = write_proposal_file(
        dir.path(),
        "c1.json",
        &serde_json::json!({
            "source_digest": "src-digest-c1",
            "session_id": "sess-conflict",
            "surprise_score": 0.65,
            "claim_text": "Cluster coordinator port is 7001",
            "scope": "project:ops",
            "evidence_refs": ["trace-1"],
            "subject": "cluster-coordinator",
            "predicate": "listen-port"
        }),
    )?;
    let c2_file = write_proposal_file(
        dir.path(),
        "c2.json",
        &serde_json::json!({
            "source_digest": "src-digest-c2",
            "session_id": "sess-conflict",
            "surprise_score": 0.88,
            "claim_text": "Cluster coordinator port is 9002",
            "scope": "project:ops",
            "evidence_refs": ["trace-2"],
            "subject": "cluster-coordinator",
            "predicate": "listen-port"
        }),
    )?;
    let unrelated_file = write_proposal_file(
        dir.path(),
        "unrelated.json",
        &serde_json::json!({
            "source_digest": "src-digest-unrelated",
            "session_id": "sess-unrelated",
            "surprise_score": 0.42,
            "claim_text": "Backup vault schedule runs nightly at 02:00 UTC",
            "scope": "project:ops",
            "evidence_refs": ["trace-3"],
            "subject": "backup-vault",
            "predicate": "schedule"
        }),
    )?;

    let r1 = propose_via_cli(&root, &c1_file, at)?;
    let r2 = propose_via_cli(&root, &c2_file, at)?;
    let r3 = propose_via_cli(&root, &unrelated_file, at)?;

    let id1 = r1["proposal_id"].as_str().expect("id1");
    let src1 = r1["source_id"].as_str().expect("src1");
    let id2 = r2["proposal_id"].as_str().expect("id2");
    let id3 = r3["proposal_id"].as_str().expect("id3");

    assert!(
        review_via_cli(&root, id1, Action("promote"), "2026-11-24T18:01:00Z")?
            .status
            .success()
    );

    // Validating C2 before promoting MUST detect the conflict with active C1!
    let val2 = review_via_cli(&root, id2, Action("validate"), "2026-11-24T18:02:00Z")?;
    assert!(val2.status.success());
    let val2_json: serde_json::Value = serde_json::from_slice(&val2.stdout).expect("json");
    assert_eq!(val2_json["has_conflicts"], true);
    assert_eq!(val2_json["conflicting_claim_ids"][0], id1);

    assert!(
        review_via_cli(&root, id2, Action("promote"), "2026-11-24T18:02:00Z")?
            .status
            .success()
    );
    assert!(
        review_via_cli(&root, id3, Action("promote"), "2026-11-24T18:02:00Z")?
            .status
            .success()
    );

    // Workspace query surfaces BOTH active claims with explicit mutual conflict flags.
    let conflicted = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "cluster coordinator port",
        "--scope",
        "project:ops",
        "--at",
        "2026-11-24T18:05:00Z",
    ])?;
    assert!(conflicted.status.success());
    let conf_json: serde_json::Value = serde_json::from_slice(&conflicted.stdout).expect("json");
    let conf_items = conf_json["items"].as_array().expect("items");
    assert_eq!(conf_items.len(), 2);
    assert_eq!(conf_json["epistemic_summary"]["conflicted_items"], 2);
    for item in conf_items {
        let flags = item["conflict_flags"].as_array().expect("conflict_flags");
        assert_eq!(flags.len(), 1);
        assert_eq!(flags[0]["kind"], "active_value_conflict");
    }

    // Now retract Claim 1 via its backing provenance source!
    let retract_src1 = run_mneme(&[
        "memory",
        "retain",
        root.to_str().expect("utf8 root"),
        "retract",
        "--scope",
        "project:ops",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "retract-src-1",
        "--source",
        src1,
    ])?;
    assert!(
        retract_src1.status.success(),
        "retain retract --source failed: {}",
        String::from_utf8_lossy(&retract_src1.stderr)
    );

    // Query again: Claim 1 MUST NOT leak, Claim 2 survives with zero conflicts and a recent retraction flag.
    let after_retract = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "cluster coordinator port",
        "--scope",
        "project:ops",
        "--at",
        "2026-11-24T18:06:00Z",
    ])?;
    assert!(after_retract.status.success());
    let after_text = String::from_utf8(after_retract.stdout).expect("utf8");
    assert!(!after_text.contains("7001"));
    let after_json: serde_json::Value = serde_json::from_str(&after_text).expect("json");
    let remaining = after_json["items"].as_array().expect("items");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0]["claim_id"], id2);
    assert_eq!(
        remaining[0]["conflict_flags"]
            .as_array()
            .expect("conflicts")
            .len(),
        0
    );
    let rec_flags = remaining[0]["recent_retraction_flags"]
        .as_array()
        .expect("retraction flags");
    assert_eq!(rec_flags.len(), 1);
    assert_eq!(rec_flags[0]["kind"], "related_claim_retracted");
    assert_eq!(rec_flags[0]["retracted_claim_id"], id1);

    // Unrelated Claim 3 remains completely untouched with zero flags.
    let unrelated_q = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "backup vault nightly",
        "--scope",
        "project:ops",
        "--at",
        "2026-11-24T18:06:00Z",
    ])?;
    assert!(unrelated_q.status.success());
    let unrel_json: serde_json::Value = serde_json::from_slice(&unrelated_q.stdout).expect("json");
    let unrel_items = unrel_json["items"].as_array().expect("items");
    assert_eq!(unrel_items.len(), 1);
    assert_eq!(unrel_items[0]["claim_id"], id3);
    assert_eq!(
        unrel_items[0]["conflict_flags"]
            .as_array()
            .expect("conflicts")
            .len(),
        0
    );
    assert_eq!(
        unrel_items[0]["recent_retraction_flags"]
            .as_array()
            .expect("retractions")
            .len(),
        0
    );

    // Now retract Claim 2 directly via `--assertion` and verify zero claims leak while Claim 3 survives.
    let retract_claim2 = run_mneme(&[
        "memory",
        "retain",
        root.to_str().expect("utf8 root"),
        "retract",
        "--scope",
        "project:ops",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "retract-claim-2",
        "--assertion",
        id2,
    ])?;
    assert!(
        retract_claim2.status.success(),
        "retain retract --assertion failed: {}",
        String::from_utf8_lossy(&retract_claim2.stderr)
    );

    let after_both = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "cluster coordinator port",
        "--scope",
        "project:ops",
        "--at",
        "2026-11-24T18:07:00Z",
    ])?;
    assert!(after_both.status.success());
    let after_both_text = String::from_utf8(after_both.stdout).expect("utf8");
    assert!(!after_both_text.contains("7001"));
    assert!(!after_both_text.contains("9002"));
    let after_both_json: serde_json::Value = serde_json::from_str(&after_both_text).expect("json");
    assert_eq!(after_both_json["items"].as_array().expect("items").len(), 0);
    assert_eq!(
        after_both_json["epistemic_summary"]["retracted_or_superseded_excluded"],
        2
    );

    let unrelated_after = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "backup vault nightly",
        "--scope",
        "project:ops",
        "--at",
        "2026-11-24T18:07:00Z",
    ])?;
    assert!(unrelated_after.status.success());
    let unrel_after_json: serde_json::Value =
        serde_json::from_slice(&unrelated_after.stdout).expect("json");
    assert_eq!(
        unrel_after_json["items"].as_array().expect("items").len(),
        1
    );
    assert_eq!(unrel_after_json["items"][0]["claim_id"], id3);
    Ok(())
}

#[test]
fn hard_item_and_byte_budgets_and_determinism_are_enforced()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let at = "2026-11-24T18:00:00Z";

    for index in 0..5_u32 {
        let path = write_proposal_file(
            dir.path(),
            &format!("budget-{index}.json"),
            &serde_json::json!({
                "source_digest": format!("budget-digest-{index}"),
                "session_id": format!("sess-budget-{index}"),
                "surprise_score": 0.5 + (f64::from(index) * 0.05),
                "claim_text": format!(
                    "Telemetry metric {index} reports nominal latency across shard {index} with verified checksum payload"
                ),
                "scope": "project:budget",
                "evidence_refs": [format!("metric-step-{index}")],
                "subject": format!("shard-{index}"),
                "predicate": "telemetry"
            }),
        )?;
        let receipt = propose_via_cli(&root, &path, at)?;
        let pid = receipt["proposal_id"].as_str().expect("proposal_id");
        assert!(
            review_via_cli(&root, pid, Action("promote"), "2026-11-24T18:01:00Z")?
                .status
                .success()
        );
    }

    // 1) Strict max-items cap.
    let item_capped = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "telemetry metric shard",
        "--scope",
        "project:budget",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "2",
        "--max-bytes",
        "8192",
    ])?;
    assert!(item_capped.status.success());
    let capped_len = item_capped.stdout.len() as u64;
    let capped_json: serde_json::Value = serde_json::from_slice(&item_capped.stdout).expect("json");
    assert_eq!(capped_json["items"].as_array().expect("items").len(), 2);
    assert_eq!(capped_json["budget"]["truncated_by_items"], true);
    assert_eq!(capped_json["budget"]["truncated_by_bytes"], false);
    assert_eq!(capped_json["budget"]["serialized_bytes"], capped_len);
    assert!(capped_len <= 8192);

    // Determinism check: identical call returns byte-for-byte identical JSON.
    let repeat = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "telemetry metric shard",
        "--scope",
        "project:budget",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "2",
        "--max-bytes",
        "8192",
    ])?;
    assert!(repeat.status.success());
    assert_eq!(item_capped.stdout, repeat.stdout);

    // 2) Strict max-bytes cap forces byte truncation well below full 5-item size.
    let byte_capped = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "telemetry metric shard",
        "--scope",
        "project:budget",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "5",
        "--max-bytes",
        "1200",
    ])?;
    assert!(
        byte_capped.status.success(),
        "byte_capped failed: {}",
        String::from_utf8_lossy(&byte_capped.stderr)
    );
    let byte_len = byte_capped.stdout.len() as u64;
    assert!(byte_len <= 1200);
    let byte_json: serde_json::Value = serde_json::from_slice(&byte_capped.stdout).expect("json");
    assert_eq!(byte_json["budget"]["serialized_bytes"], byte_len);
    assert_eq!(byte_json["budget"]["truncated_by_bytes"], true);
    let returned = byte_json["items"].as_array().expect("items").len();
    assert!(returned < 5);

    // 3) Single oversized claim text is truncated on a UTF-8 boundary to honor `--max-bytes`.
    let huge_text = format!("Telemetry jumbo payload {}", "x".repeat(1200));
    let huge_path = write_proposal_file(
        dir.path(),
        "budget-huge.json",
        &serde_json::json!({
            "source_digest": "budget-digest-huge",
            "session_id": "sess-budget-huge",
            "surprise_score": 0.99,
            "claim_text": huge_text,
            "scope": "project:budget-huge",
            "evidence_refs": ["metric-step-huge"],
            "subject": "shard-huge",
            "predicate": "telemetry"
        }),
    )?;
    let huge_receipt = propose_via_cli(&root, &huge_path, at)?;
    let huge_pid = huge_receipt["proposal_id"].as_str().expect("huge pid");
    assert!(
        review_via_cli(&root, huge_pid, Action("promote"), "2026-11-24T18:01:00Z")?
            .status
            .success()
    );
    let huge_capped = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "telemetry jumbo payload",
        "--scope",
        "project:budget-huge",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "1",
        "--max-bytes",
        "1500",
    ])?;
    assert!(
        huge_capped.status.success(),
        "huge_capped failed: {}",
        String::from_utf8_lossy(&huge_capped.stderr)
    );
    let huge_len = huge_capped.stdout.len() as u64;
    assert!(huge_len <= 1500);
    let huge_json: serde_json::Value = serde_json::from_slice(&huge_capped.stdout).expect("json");
    assert_eq!(huge_json["budget"]["serialized_bytes"], huge_len);
    assert_eq!(huge_json["budget"]["truncated_by_bytes"], true);
    assert_eq!(huge_json["items"].as_array().expect("items").len(), 1);
    assert_eq!(huge_json["items"][0]["text_truncated"], true);

    // 4) Tight budget above minimal envelope drops items to empty rather than exceeding max-bytes.
    let tight_empty = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "telemetry jumbo payload",
        "--scope",
        "project:budget-huge",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-items",
        "1",
        "--max-bytes",
        "900",
    ])?;
    assert!(
        tight_empty.status.success(),
        "tight_empty failed: {}",
        String::from_utf8_lossy(&tight_empty.stderr)
    );
    let tight_len = tight_empty.stdout.len() as u64;
    assert!(tight_len <= 900);
    let tight_json: serde_json::Value = serde_json::from_slice(&tight_empty.stdout).expect("json");
    assert_eq!(tight_json["budget"]["serialized_bytes"], tight_len);
    assert_eq!(tight_json["budget"]["truncated_by_bytes"], true);
    assert_eq!(tight_json["items"].as_array().expect("items").len(), 0);

    // 5) Impossibly small max-bytes refuses cleanly instead of violating the byte cap.
    let too_small = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "telemetry",
        "--scope",
        "project:budget",
        "--at",
        "2026-11-24T18:05:00Z",
        "--max-bytes",
        "64",
    ])?;
    assert!(!too_small.status.success());
    assert!(too_small.stdout.is_empty());
    Ok(())
}

#[test]
fn workspace_query_rechecks_read_only_bundle_against_current_generation()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let mut reader = mneme_store::Workspace::open_read_only(&root, Default::default())
        .expect("open read-only workspace");
    let request = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: String::new(),
        scope: Some(mneme_cli::globalworkspace::parse_scope_id("project:demo").expect("scope")),
        at: mneme_core::Timestamp::parse("2026-11-24T18:00:00Z").expect("time"),
        max_items: 1,
        max_bytes: 1024,
        disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
        actor: "test-reader".to_owned(),
    };
    let packed = mneme_cli::globalworkspace::read::workspace_query(&mut reader, &request)
        .expect("current query");
    let pinned = packed.bundle.eligibility_generation;
    assert_eq!(packed.recheck_eligibility(&reader), Ok(()));

    // Begin a writer after the reader opened and leave its WAL live.
    let mut writer = mneme_store::Workspace::open(&root, Default::default()).expect("open writer");
    let current = writer
        .advance_eligibility_barrier()
        .expect("advance barrier");
    let stale = mneme_cli::globalworkspace::WorkspaceError::StaleEligibility { pinned, current };
    assert_eq!(packed.recheck_eligibility(&reader), Err(stale.clone()));
    match mneme_cli::globalworkspace::read::workspace_query(&mut reader, &request) {
        Ok(fresh) => assert_eq!(fresh.bundle.eligibility_generation, current),
        Err(error) => assert_eq!(error, stale),
    }
    Ok(())
}

#[test]
fn point_in_time_filtering_and_direct_library_api_contract()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    let mut workspace = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace");

    let t1 = mneme_core::Timestamp::parse("2026-11-24T12:00:00Z").expect("t1");
    let r_early = mneme_cli::globalworkspace::proposals::propose_consolidation(
        &mut workspace,
        &mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest {
            input: mneme_cli::globalworkspace::proposals::ProvisionalConsolidationInput {
                source_digest: "early-digest".to_owned(),
                session_id: "sess-time".to_owned(),
                surprise_score: 0.55,
                claim_text: "Window A canary release is active".to_owned(),
                scope: "project:time-a".to_owned(),
                evidence_refs: vec!["deploy-window-a".to_owned()],
                subject: Some("canary".to_owned()),
                predicate: Some("release-window".to_owned()),
                valid_from: Some("2026-11-24T12:00:00Z".to_owned()),
                valid_until: Some("2026-11-24T13:00:00Z".to_owned()),
            },
            actor: "fast-loop".to_owned(),
            idempotency_key: None,
            at: t1,
        },
    )
    .expect("propose early");

    let r_late = mneme_cli::globalworkspace::proposals::propose_consolidation(
        &mut workspace,
        &mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest {
            input: mneme_cli::globalworkspace::proposals::ProvisionalConsolidationInput {
                source_digest: "late-digest".to_owned(),
                session_id: "sess-time".to_owned(),
                surprise_score: 0.60,
                claim_text: "Window B stable release is active".to_owned(),
                scope: "project:time-b".to_owned(),
                evidence_refs: vec!["deploy-window-b".to_owned()],
                subject: Some("stable".to_owned()),
                predicate: Some("release-window".to_owned()),
                valid_from: Some("2026-11-24T14:00:00Z".to_owned()),
                valid_until: None,
            },
            actor: "fast-loop".to_owned(),
            idempotency_key: None,
            at: t1,
        },
    )
    .expect("propose late");

    let early_id = mneme_core::RecordId::from_hex(&r_early.proposal_id).expect("early id");
    let late_id = mneme_core::RecordId::from_hex(&r_late.proposal_id).expect("late id");

    for pid in [early_id, late_id] {
        let promoted = mneme_cli::globalworkspace::proposals::review_consolidation(
            &mut workspace,
            &mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest {
                proposal_id: pid,
                action: mneme_cli::globalworkspace::proposals::ReviewAction::Promote,
                actor: "reviewer".to_owned(),
                policy: "test-policy".to_owned(),
                rationale: "verified".to_owned(),
                at: t1,
                idempotency_key: None,
            },
        )
        .expect("promote");
        assert_eq!(promoted.lifecycle, "accepted");
    }

    // Query across all non-hypothetical scopes (scope = None) at 12:30 -> only early claim.
    let mid_early = mneme_core::Timestamp::parse("2026-11-24T12:30:00Z").expect("mid_early");
    let q_early = mneme_cli::globalworkspace::read::workspace_query(
        &mut workspace,
        &mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
            query: "release active".to_owned(),
            scope: None,
            at: mid_early,
            max_items: 4,
            max_bytes: 4096,
            disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
            actor: "agent-loop".to_owned(),
        },
    )
    .expect("query early");
    assert_eq!(q_early.bundle.items.len(), 1);
    assert_eq!(q_early.bundle.items[0].claim_id, r_early.proposal_id);
    assert_eq!(
        q_early.bundle.budget.serialized_bytes,
        q_early.serialized_json.len() as u64
    );

    // Query at 14:30 -> early claim expired, only late claim returned.
    let mid_late = mneme_core::Timestamp::parse("2026-11-24T14:30:00Z").expect("mid_late");
    let q_late = mneme_cli::globalworkspace::read::workspace_query(
        &mut workspace,
        &mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
            query: "release active".to_owned(),
            scope: None,
            at: mid_late,
            max_items: 4,
            max_bytes: 4096,
            disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
            actor: "agent-loop".to_owned(),
        },
    )
    .expect("query late");
    assert_eq!(q_late.bundle.items.len(), 1);
    assert_eq!(q_late.bundle.items[0].claim_id, r_late.proposal_id);
    Ok(())
}

#[test]
fn upstream_source_ancestry_retraction_invalidates_derived_belief_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;

    let mut workspace = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open workspace");

    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "ancestry").expect("scope");
    let upstream_source_id = mneme_core::RecordId::from_bytes([0x42; 16]);
    let upstream_source_rev = mneme_core::RevisionId::from_bytes([0x43; 16]);
    let (src_draft, blob_draft) = mneme_memory::build_source(
        upstream_source_id,
        upstream_source_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"upstream observation: rotor speed limit is 4200 rpm",
            media_type: "text/plain",
            entity: None,
            path_hint: Some("logs/upstream.txt"),
        },
    )
    .expect("build upstream source");

    {
        let mut memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        memory
            .commit(mneme_memory::Batch {
                actor: "ingestor".to_owned(),
                scope: scope.clone(),
                idempotency_key: "seed-upstream-source".to_owned(),
                records: vec![src_draft],
                source_blobs: vec![blob_draft],
                publications: Vec::new(),
            })
            .expect("commit upstream source");
    }

    let t = mneme_core::Timestamp::parse("2026-11-24T18:00:00Z").expect("ts");

    // Proposal derived from the upstream source (passing its RecordId in evidence_refs).
    let derived = mneme_cli::globalworkspace::proposals::propose_consolidation(
        &mut workspace,
        &mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest {
            input: mneme_cli::globalworkspace::proposals::ProvisionalConsolidationInput {
                source_digest: "derived-from-upstream".to_owned(),
                session_id: "sess-ancestry".to_owned(),
                surprise_score: 0.77,
                claim_text: "Rotor speed limit is 4200 rpm".to_owned(),
                scope: "project:ancestry".to_owned(),
                evidence_refs: vec![upstream_source_id.to_hex()],
                subject: Some("rotor-unit".to_owned()),
                predicate: Some("speed-limit".to_owned()),
                valid_from: None,
                valid_until: None,
            },
            actor: "fast-loop".to_owned(),
            idempotency_key: None,
            at: t,
        },
    )
    .expect("propose derived");

    // Unrelated independent proposal in the same scope.
    let independent = mneme_cli::globalworkspace::proposals::propose_consolidation(
        &mut workspace,
        &mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest {
            input: mneme_cli::globalworkspace::proposals::ProvisionalConsolidationInput {
                source_digest: "independent-source".to_owned(),
                session_id: "sess-independent".to_owned(),
                surprise_score: 0.61,
                claim_text: "Coolant sensor nominal threshold is 65 C".to_owned(),
                scope: "project:ancestry".to_owned(),
                evidence_refs: vec!["sensor-log-9".to_owned()],
                subject: Some("coolant-sensor".to_owned()),
                predicate: Some("threshold".to_owned()),
                valid_from: None,
                valid_until: None,
            },
            actor: "fast-loop".to_owned(),
            idempotency_key: None,
            at: t,
        },
    )
    .expect("propose independent");

    for pid_hex in [&derived.proposal_id, &independent.proposal_id] {
        let pid = mneme_core::RecordId::from_hex(pid_hex).expect("pid");
        mneme_cli::globalworkspace::proposals::review_consolidation(
            &mut workspace,
            &mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest {
                proposal_id: pid,
                action: mneme_cli::globalworkspace::proposals::ReviewAction::Promote,
                actor: "reviewer".to_owned(),
                policy: "manual-review".to_owned(),
                rationale: "approved".to_owned(),
                at: t,
                idempotency_key: None,
            },
        )
        .expect("promote");
    }

    // Drop workspace handle before CLI retention command.
    drop(workspace);

    // Retract the UPSTREAM source via `mneme memory retain retract --source`.
    let retracted = run_mneme(&[
        "memory",
        "retain",
        root.to_str().expect("utf8 root"),
        "retract",
        "--scope",
        "project:ancestry",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "retract-upstream-source",
        "--source",
        &upstream_source_id.to_hex(),
    ])?;
    assert!(
        retracted.status.success(),
        "upstream source retract failed: {}",
        String::from_utf8_lossy(&retracted.stderr)
    );

    // Derived claim MUST disappear cleanly (zero 4200 rpm leaked), while independent claim survives.
    let q_derived = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "rotor speed 4200",
        "--scope",
        "project:ancestry",
        "--at",
        "2026-11-24T18:05:00Z",
    ])?;
    assert!(q_derived.status.success());
    let derived_out = String::from_utf8(q_derived.stdout).expect("utf8");
    assert!(!derived_out.contains("4200 rpm"));
    let derived_json: serde_json::Value = serde_json::from_str(&derived_out).expect("json");
    assert_eq!(derived_json["items"].as_array().expect("items").len(), 0);

    let q_indep = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "coolant threshold",
        "--scope",
        "project:ancestry",
        "--at",
        "2026-11-24T18:05:00Z",
    ])?;
    assert!(q_indep.status.success());
    let indep_json: serde_json::Value = serde_json::from_slice(&q_indep.stdout).expect("json");
    let indep_items = indep_json["items"].as_array().expect("items");
    assert_eq!(indep_items.len(), 1);
    assert_eq!(indep_items[0]["claim_id"], independent.proposal_id);
    Ok(())
}

#[test]
fn retracted_and_non_accepted_assertion_ancestry_is_blocked_across_lifecycle_and_queries()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let at = "2026-11-24T18:00:00Z";

    // 1) Reject P1, then attempt to propose P2 citing P1 -> MUST fail without mutating workspace.
    let p1_file = write_proposal_file(
        dir.path(),
        "anc-p1.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p1",
            "session_id": "sess-anc",
            "surprise_score": 0.7,
            "claim_text": "Rejected ancestor claim P1",
            "scope": "project:anc",
            "evidence_refs": ["step-1"],
            "subject": "anc-node-1",
            "predicate": "state"
        }),
    )?;
    let p1 = propose_via_cli(&root, &p1_file, at)?;
    let p1_id = p1["proposal_id"].as_str().expect("p1_id");
    assert!(
        review_via_cli(&root, p1_id, Action("reject"), "2026-11-24T18:01:00Z")?
            .status
            .success()
    );

    let p2_file = write_proposal_file(
        dir.path(),
        "anc-p2.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p2",
            "session_id": "sess-anc",
            "surprise_score": 0.8,
            "claim_text": "Derived claim P2 citing rejected P1",
            "scope": "project:anc",
            "evidence_refs": [p1_id],
            "subject": "never-committed-subject",
            "predicate": "state"
        }),
    )?;
    let before_refusal = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open")
    .current_revision()
    .expect("rev");

    let p2_out = run_mneme(&[
        "memory",
        "propose-consolidation",
        root.to_str().expect("utf8 root"),
        "--input",
        p2_file.to_str().expect("utf8 path"),
        "--at",
        at,
    ])?;
    assert!(!p2_out.status.success());

    let after_refusal_ws = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open");
    assert_eq!(
        after_refusal_ws.current_revision().expect("rev"),
        before_refusal
    );
    let has_dangling = after_refusal_ws
        .snapshot()
        .expect("snap")
        .records
        .iter()
        .any(|record| {
            record
                .payload
                .get("label")
                .and_then(mneme_core::Value::as_string)
                == Some("never-committed-subject")
        });
    assert!(!has_dangling);
    drop(after_refusal_ws);

    // 2) Unpromoted P3 -> P4 citing P3 cannot validate or promote until P3 is Accepted.
    let p3_file = write_proposal_file(
        dir.path(),
        "anc-p3.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p3",
            "session_id": "sess-anc",
            "surprise_score": 0.7,
            "claim_text": "Still provisional ancestor P3",
            "scope": "project:anc",
            "evidence_refs": ["step-3"],
            "subject": "anc-node-3",
            "predicate": "state"
        }),
    )?;
    let p3 = propose_via_cli(&root, &p3_file, at)?;
    let p3_id = p3["proposal_id"].as_str().expect("p3_id");

    let p4_file = write_proposal_file(
        dir.path(),
        "anc-p4.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p4",
            "session_id": "sess-anc",
            "surprise_score": 0.75,
            "claim_text": "Derived claim P4 citing provisional P3",
            "scope": "project:anc",
            "evidence_refs": [p3_id],
            "subject": "anc-node-4",
            "predicate": "state"
        }),
    )?;
    let p4 = propose_via_cli(&root, &p4_file, at)?;
    let p4_id = p4["proposal_id"].as_str().expect("p4_id");

    let p4_val = review_via_cli(&root, p4_id, Action("validate"), "2026-11-24T18:02:00Z")?;
    assert!(p4_val.status.success());
    let p4_val_json: serde_json::Value = serde_json::from_slice(&p4_val.stdout).expect("json");
    assert_eq!(p4_val_json["valid"], false);
    assert_eq!(p4_val_json["promotable"], false);

    let p4_prom = review_via_cli(&root, p4_id, Action("promote"), "2026-11-24T18:02:00Z")?;
    assert!(!p4_prom.status.success());

    // 3) Promote P5 -> promote P6 citing P5 -> promote sibling P6_sib on same (subject, predicate)
    //    -> mark P6 disputed or keep accepted -> retract P5 -> verify P6 is excluded even with
    //    --include-disputed and P6_sib receives a recent_retraction_flag for P6.
    let p5_file = write_proposal_file(
        dir.path(),
        "anc-p5.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p5",
            "session_id": "sess-anc",
            "surprise_score": 0.8,
            "claim_text": "Accepted ancestor P5 baseline",
            "scope": "project:anc",
            "evidence_refs": ["step-5"],
            "subject": "anc-node-5",
            "predicate": "state"
        }),
    )?;
    let p5 = propose_via_cli(&root, &p5_file, at)?;
    let p5_id = p5["proposal_id"].as_str().expect("p5_id");
    assert!(
        review_via_cli(&root, p5_id, Action("promote"), "2026-11-24T18:02:00Z")?
            .status
            .success()
    );

    let p6_file = write_proposal_file(
        dir.path(),
        "anc-p6.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p6",
            "session_id": "sess-anc",
            "surprise_score": 0.85,
            "claim_text": "Derived claim P6 canary-token-777",
            "scope": "project:anc",
            "evidence_refs": [p5_id],
            "subject": "anc-derived-target",
            "predicate": "derived-state"
        }),
    )?;
    let p6 = propose_via_cli(&root, &p6_file, at)?;
    let p6_id = p6["proposal_id"].as_str().expect("p6_id");
    assert!(
        review_via_cli(&root, p6_id, Action("promote"), "2026-11-24T18:02:00Z")?
            .status
            .success()
    );

    let p6_sib_file = write_proposal_file(
        dir.path(),
        "anc-p6-sib.json",
        &serde_json::json!({
            "source_digest": "anc-digest-p6-sib",
            "session_id": "sess-anc-sib",
            "surprise_score": 0.86,
            "claim_text": "Independent sibling claim for derived target",
            "scope": "project:anc",
            "evidence_refs": ["independent-step-6"],
            "subject": "anc-derived-target",
            "predicate": "derived-state"
        }),
    )?;
    let p6_sib = propose_via_cli(&root, &p6_sib_file, at)?;
    let p6_sib_id = p6_sib["proposal_id"].as_str().expect("p6_sib_id");
    assert!(
        review_via_cli(&root, p6_sib_id, Action("promote"), "2026-11-24T18:02:00Z")?
            .status
            .success()
    );

    // Mark P6 as Disputed via a ConflictResolution decision so we also test `--include-disputed`.
    {
        let mut ws = mneme_store::Workspace::open(
            &root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("open");
        let p6_rec_id = mneme_core::RecordId::from_hex(p6_id).expect("p6 rec");
        let base_rev = ws.current_revision().expect("rev");
        let view = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator)
            .view()
            .expect("view");
        let p6_view = view.assertion(p6_rec_id).expect("p6 view");
        let dec_id = mneme_core::RecordId::from_bytes([0x91; 16]);
        let dec_rev = mneme_core::RevisionId::from_bytes([0x92; 16]);
        let next_rev = mneme_core::RevisionId::from_bytes([0x93; 16]);
        let ev_refs: Vec<mneme_core::Reference> = p6_view
            .evidence
            .iter()
            .map(|id| mneme_core::Reference::local(*id, mneme_core::RecordKind::Evidence))
            .collect();
        let dec_draft = mneme_memory::build_decision(
            dec_id,
            dec_rev,
            &p6_view.record.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::ConflictResolution,
                target: p6_rec_id,
                actor: "local-reviewer",
                policy: "dispute-test",
                input_revision: base_rev,
                outcome: "disputed",
                rationale: "mark disputed for test",
                evidence: &ev_refs,
                related: &[],
            },
        );
        let rev_draft = mneme_memory::build_assertion_revision(
            &p6_view.record,
            next_rev,
            mneme_core::Lifecycle::Disputed,
            mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
            None,
        );
        let mut memory = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        memory
            .commit_at_base(
                mneme_memory::Batch {
                    actor: "local-reviewer".to_owned(),
                    scope: p6_view.record.scope.clone(),
                    idempotency_key: "mark-p6-disputed".to_owned(),
                    records: vec![dec_draft, rev_draft],
                    source_blobs: Vec::new(),
                    publications: Vec::new(),
                },
                base_rev,
            )
            .expect("commit disputed");
    }

    // Now retract ancestor P5.
    let retract_p5 = run_mneme(&[
        "memory",
        "retain",
        root.to_str().expect("utf8 root"),
        "retract",
        "--scope",
        "project:anc",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "retract-p5",
        "--assertion",
        p5_id,
    ])?;
    assert!(
        retract_p5.status.success(),
        "retract P5 failed: {}",
        String::from_utf8_lossy(&retract_p5.stderr)
    );

    // Query with --include-disputed: P6 MUST NOT leak, only P6_sib is returned,
    // P6_sib has zero conflict_flags and carries a recent_retraction_flag for P6.
    let q_disputed = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "derived target",
        "--scope",
        "project:anc",
        "--at",
        "2026-11-24T18:05:00Z",
        "--include-disputed",
    ])?;
    assert!(q_disputed.status.success());
    let out_text = String::from_utf8(q_disputed.stdout).expect("utf8");
    assert!(!out_text.contains("canary-token-777"));
    let out_json: serde_json::Value = serde_json::from_str(&out_text).expect("json");
    let items = out_json["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["claim_id"], p6_sib_id);
    assert_eq!(
        items[0]["conflict_flags"]
            .as_array()
            .expect("conflicts")
            .len(),
        0
    );
    let rec_flags = items[0]["recent_retraction_flags"]
        .as_array()
        .expect("retraction flags");
    assert!(
        rec_flags
            .iter()
            .any(|flag| flag["retracted_claim_id"] == p6_id)
    );
    Ok(())
}

#[test]
fn individual_retraction_on_shared_healthy_source_does_not_falsely_flag_unrelated_claim()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;

    let mut ws = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "shared").expect("scope");
    let ts = mneme_core::Timestamp::parse("2026-11-24T18:00:00Z").expect("ts");

    let shared_src = mneme_core::RecordId::from_bytes([0x61; 16]);
    let shared_src_rev = mneme_core::RevisionId::from_bytes([0x62; 16]);
    let (src_draft, blob_draft) = mneme_memory::build_source(
        shared_src,
        shared_src_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: b"shared healthy release note mentioning alpha and beta",
            media_type: "text/plain",
            entity: None,
            path_hint: Some("notes/shared.txt"),
        },
    )
    .expect("build source");

    let ent_a = mneme_core::RecordId::from_bytes([0x63; 16]);
    let ent_b = mneme_core::RecordId::from_bytes([0x64; 16]);
    let a1 = mneme_core::RecordId::from_bytes([0x65; 16]);
    let a2 = mneme_core::RecordId::from_bytes([0x66; 16]);
    let ev1 = mneme_core::RecordId::from_bytes([0x67; 16]);
    let ev2 = mneme_core::RecordId::from_bytes([0x68; 16]);

    let make_entity = |id: mneme_core::RecordId, rev_b: u8, label: &str| mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: id,
        revision_id: mneme_core::RevisionId::from_bytes([rev_b; 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("topic"),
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
    };

    let span = mneme_core::SourceSpan::new(0, 20).expect("span");
    let ev1_draft = mneme_memory::build_evidence(
        ev1,
        mneme_core::RevisionId::from_bytes([0x71; 16]),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: a1,
            source: shared_src,
            source_revision: shared_src_rev,
            span: Some(span),
            anchor: Some("a1"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let ev2_draft = mneme_memory::build_evidence(
        ev2,
        mneme_core::RevisionId::from_bytes([0x72; 16]),
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: a2,
            source: shared_src,
            source_revision: shared_src_rev,
            span: Some(span),
            anchor: Some("a2"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let a1_draft = mneme_memory::build_proposed_assertion(
        a1,
        mneme_core::RevisionId::from_bytes([0x73; 16]),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: ent_a,
            predicate: "alpha-flag",
            value: mneme_core::Value::string("Alpha feature enabled"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::since(ts),
            evidence: &[mneme_core::Reference::local(
                ev1,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    let a2_draft = mneme_memory::build_proposed_assertion(
        a2,
        mneme_core::RevisionId::from_bytes([0x74; 16]),
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: ent_b,
            predicate: "beta-flag",
            value: mneme_core::Value::string("Beta feature enabled"),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "author",
            valid_time: mneme_core::ValidTime::since(ts),
            evidence: &[mneme_core::Reference::local(
                ev2,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );

    {
        let mut memory = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        memory
            .commit(mneme_memory::Batch {
                actor: "author".to_owned(),
                scope: scope.clone(),
                idempotency_key: "seed-shared-source-claims".to_owned(),
                records: vec![
                    src_draft,
                    make_entity(ent_a, 0x75, "alpha-svc"),
                    make_entity(ent_b, 0x76, "beta-svc"),
                    ev1_draft,
                    ev2_draft,
                    a1_draft,
                    a2_draft,
                ],
                source_blobs: vec![blob_draft],
                publications: Vec::new(),
            })
            .expect("commit shared claims");
    }

    for aid in [a1, a2] {
        mneme_cli::globalworkspace::proposals::review_consolidation(
            &mut ws,
            &mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest {
                proposal_id: aid,
                action: mneme_cli::globalworkspace::proposals::ReviewAction::Promote,
                actor: "reviewer".to_owned(),
                policy: "manual".to_owned(),
                rationale: "ok".to_owned(),
                at: ts,
                idempotency_key: None,
            },
        )
        .expect("promote");
    }
    drop(ws);

    // Individually retract A1 ONLY (shared_src remains completely healthy).
    let retracted = run_mneme(&[
        "memory",
        "retain",
        root.to_str().expect("utf8 root"),
        "retract",
        "--scope",
        "project:shared",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "retract-a1-only",
        "--assertion",
        &a1.to_hex(),
    ])?;
    assert!(retracted.status.success());

    // Query A2: MUST have zero false-positive `recent_retraction_flags`.
    let q_a2 = run_mneme(&[
        "memory",
        "workspace-query",
        root.to_str().expect("utf8 root"),
        "--query",
        "beta feature enabled",
        "--scope",
        "project:shared",
        "--at",
        "2026-11-24T18:05:00Z",
    ])?;
    assert!(q_a2.status.success());
    let a2_json: serde_json::Value = serde_json::from_slice(&q_a2.stdout).expect("json");
    let items = a2_json["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["claim_id"], a2.to_hex());
    assert_eq!(
        items[0]["recent_retraction_flags"]
            .as_array()
            .expect("retraction flags")
            .len(),
        0
    );
    Ok(())
}

#[test]
fn distinct_validity_windows_produce_distinct_proposals_and_replay_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let at = "2026-11-24T18:00:00Z";

    let w1_file = write_proposal_file(
        dir.path(),
        "window-1.json",
        &serde_json::json!({
            "source_digest": "same-digest",
            "session_id": "same-sess",
            "surprise_score": 0.5,
            "claim_text": "Maintenance window active",
            "scope": "project:windows",
            "evidence_refs": ["schedule-ref"],
            "subject": "cluster",
            "predicate": "maintenance",
            "valid_from": "2026-11-24T10:00:00Z",
            "valid_until": "2026-11-24T11:00:00Z"
        }),
    )?;
    let w2_file = write_proposal_file(
        dir.path(),
        "window-2.json",
        &serde_json::json!({
            "source_digest": "same-digest",
            "session_id": "same-sess",
            "surprise_score": 0.5,
            "claim_text": "Maintenance window active",
            "scope": "project:windows",
            "evidence_refs": ["schedule-ref"],
            "subject": "cluster",
            "predicate": "maintenance",
            "valid_from": "2026-11-24T14:00:00Z",
            "valid_until": "2026-11-24T15:00:00Z"
        }),
    )?;

    let r1 = propose_via_cli(&root, &w1_file, at)?;
    let r2 = propose_via_cli(&root, &w2_file, at)?;
    assert_eq!(r1["replayed"], false);
    assert_eq!(r2["replayed"], false);
    assert_ne!(r1["proposal_id"], r2["proposal_id"]);

    let r1_replay = propose_via_cli(&root, &w1_file, at)?;
    assert_eq!(r1_replay["replayed"], true);
    assert_eq!(r1_replay["proposal_id"], r1["proposal_id"]);
    Ok(())
}
