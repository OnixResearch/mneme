//! End-to-end offline CLI integration tests for `mneme lab ingest` and
//! `mneme lab frontier` (`mneme.lab-run.v1` + `mneme.labs-knowledge-loop`).
#![allow(clippy::expect_used)] // Test fixtures fail by panic at the fixture boundary, never in production code.

fn run(args: &[&str]) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn init_workspace(
    dir: &std::path::Path,
) -> Result<(std::path::PathBuf, String), Box<dyn std::error::Error>> {
    let root = dir.join("vault");
    let root_text = root.to_str().ok_or("utf8 root")?;
    let init = run(&["workspace", "init", root_text])?;
    assert!(init.status.success(), "{}", stderr(&init));
    let json: serde_json::Value = serde_json::from_str(&stdout(&init))?;
    let revision = json["revision"].as_str().ok_or("revision")?.to_owned();
    Ok((root, revision))
}

fn open_readonly_snapshot(
    root: &std::path::Path,
) -> Result<mneme_store::Snapshot, Box<dyn std::error::Error>> {
    let ws = mneme_store::Workspace::open_read_only(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?;
    Ok(ws.snapshot()?)
}

fn write_standard_run(
    dir: &std::path::Path,
    inputs: &serde_json::Value,
    results: &serde_json::Value,
    summary: Option<&str>,
    include_complete: CompleteMarker,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("inputs.json"),
        serde_json::to_string_pretty(inputs)?,
    )?;
    std::fs::write(
        dir.join("results.json"),
        serde_json::to_string_pretty(results)?,
    )?;
    if let Some(md) = summary {
        std::fs::write(dir.join("summary.md"), md)?;
    }
    if include_complete == CompleteMarker::Present {
        std::fs::write(dir.join("COMPLETE"), "")?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompleteMarker {
    Present,
    Absent,
}

#[test]
fn missing_complete_marker_fails_closed_with_zero_records() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir().expect("tempdir");
    let (vault, genesis_rev) = init_workspace(temp.path())?;
    let run_dir = temp.path().join("incomplete-run");

    write_standard_run(
        &run_dir,
        &serde_json::json!({
            "schema": "memory-lab.inputs.v1",
            "suite_id": "correction-retraction-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "b274a31"
        }),
        &serde_json::json!({
            "schema": "memory-lab.report.v1",
            "suite_id": "correction-retraction-v1",
            "outcome": "verified",
            "arms": [{ "name": "mneme", "retraction_leaks": 0, "passed": true }]
        }),
        Some("# Incomplete Run\n"),
        CompleteMarker::Absent,
    )?;

    let out = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        run_dir.to_str().expect("run_dir"),
        "--lab",
        "memory-lab",
    ])?;
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("COMPLETE"),
        "expected COMPLETE marker diagnostic, got: {err}"
    );

    // Confirm strictly zero records committed and workspace head unchanged.
    let snap = open_readonly_snapshot(&vault)?;
    assert_eq!(snap.revision.to_hex(), genesis_rev);
    assert_eq!(snap.records.len(), 0);

    // Confirm there is no bypass flag such as --allow-incomplete-marker.
    let bypass = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        run_dir.to_str().expect("run_dir"),
        "--lab",
        "memory-lab",
        "--allow-incomplete-marker",
    ])?;
    assert!(!bypass.status.success());
    Ok(())
}

#[test]
fn malformed_json_and_symlink_escape_fail_closed_with_zero_records()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir().expect("tempdir");
    let (vault, genesis_rev) = init_workspace(temp.path())?;

    // Case 1: Malformed JSON with COMPLETE present.
    let bad_json_dir = temp.path().join("malformed-run");
    std::fs::create_dir_all(&bad_json_dir).expect("mkdir");
    std::fs::write(bad_json_dir.join("inputs.json"), r#"{"suite_id":"bad"}"#).expect("inputs");
    std::fs::write(bad_json_dir.join("results.json"), "{not valid json").expect("results");
    std::fs::write(bad_json_dir.join("COMPLETE"), "").expect("complete");

    let bad_out = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        bad_json_dir.to_str().expect("bad_json_dir"),
        "--lab",
        "security-lab",
    ])?;
    assert!(!bad_out.status.success());
    assert!(
        stderr(&bad_out).contains("malformed JSON"),
        "expected malformed JSON error, got: {}",
        stderr(&bad_out)
    );

    // Case 2: Symlink escape outside RUN_DIR.
    let outside_secret = temp.path().join("outside-secret.json");
    std::fs::write(&outside_secret, r#"{"secret":"escaped"}"#).expect("write outside");
    let escape_dir = temp.path().join("symlink-escape-run");
    std::fs::create_dir_all(&escape_dir).expect("mkdir");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside_secret, escape_dir.join("inputs.json"))
        .expect("create escaping symlink");
    std::fs::write(
        escape_dir.join("results.json"),
        r#"{"suite_id":"escape-test","outcome":"verified"}"#,
    )
    .expect("results");
    std::fs::write(escape_dir.join("COMPLETE"), "").expect("complete");

    let escape_out = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        escape_dir.to_str().expect("escape_dir"),
        "--lab",
        "security-lab",
    ])?;
    assert!(!escape_out.status.success());
    assert!(
        stderr(&escape_out).contains("symlink escape"),
        "expected symlink escape error, got: {}",
        stderr(&escape_out)
    );

    let snap = open_readonly_snapshot(&vault)?;
    assert_eq!(snap.revision.to_hex(), genesis_rev);
    assert_eq!(snap.records.len(), 0);
    Ok(())
}

#[test]
fn memory_lab_and_security_lab_ingest_atomically_replay_idempotently_and_keep_blockers_proposed()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir().expect("tempdir");
    let (vault, _genesis) = init_workspace(temp.path())?;

    // Synthetic flake.lock for toolchain_digest BLAKE3 check.
    let flake_lock = temp.path().join("flake.lock");
    let flake_bytes = br#"{"nodes":{"root":{}},"version":7}"#;
    std::fs::write(&flake_lock, flake_bytes).expect("write flake.lock");
    let expected_toolchain = mneme_core::ContentDigest::of_source_bytes(flake_bytes).to_hex();

    // 1. Valid memory-lab fixture run.
    let mem_dir = temp.path().join("memory-lab-run");
    write_standard_run(
        &mem_dir,
        &serde_json::json!({
            "schema": "memory-lab.inputs.v1",
            "suite_id": "correction-retraction-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "b274a31000000000000000000000000000000000"
        }),
        &serde_json::json!({
            "schema": "memory-lab.report.v1",
            "suite_id": "correction-retraction-v1",
            "outcome": "verified",
            "arms": [
                { "name": "mneme-lexical", "retraction_leaks": 0, "stale_leaks": 0, "passed": true }
            ]
        }),
        Some("# memory-lab correction-retraction-v1\nAll assertions passed.\n"),
        CompleteMarker::Present,
    )?;

    let first_mem = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        mem_dir.to_str().expect("mem_dir"),
        "--lab",
        "memory-lab",
        "--flake-lock",
        flake_lock.to_str().expect("flake_lock"),
    ])?;
    assert!(first_mem.status.success(), "{}", stderr(&first_mem));
    let mem_json: serde_json::Value =
        serde_json::from_str(&stdout(&first_mem)).expect("mem ingest json");
    assert_eq!(mem_json["schema"], "mneme.lab-run.v1");
    assert_eq!(mem_json["lab"], "memory-lab");
    assert_eq!(mem_json["suite"], "correction-retraction-v1");
    assert_eq!(mem_json["targetRepo"], "OnixResearch/mneme");
    assert_eq!(
        mem_json["targetRev"],
        "b274a31000000000000000000000000000000000"
    );
    assert_eq!(mem_json["toolchainDigest"], expected_toolchain);
    assert_eq!(mem_json["outcome"], "verified");
    assert_eq!(mem_json["verdictRelation"], "verifies");
    assert_eq!(mem_json["committed"], true);
    assert_eq!(mem_json["replayed"], false);
    assert_eq!(mem_json["sources"].as_array().expect("sources").len(), 3);
    assert_eq!(
        mem_json["proposedBlockers"]
            .as_array()
            .expect("blockers")
            .len(),
        0
    );
    for src in mem_json["sources"].as_array().expect("sources") {
        assert_eq!(src["algorithm"], "blake3");
    }

    // Idempotent replay of the exact same memory-lab run directory.
    let replay_mem = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        mem_dir.to_str().expect("mem_dir"),
        "--lab",
        "memory-lab",
        "--flake-lock",
        flake_lock.to_str().expect("flake_lock"),
    ])?;
    assert!(replay_mem.status.success(), "{}", stderr(&replay_mem));
    let replay_json: serde_json::Value =
        serde_json::from_str(&stdout(&replay_mem)).expect("replay json");
    assert_eq!(replay_json["committed"], false);
    assert_eq!(replay_json["replayed"], true);
    assert_eq!(replay_json["recordsWritten"], 0);
    assert_eq!(replay_json["revision"], mem_json["revision"]);

    // 2. Security-lab fixture run with a failing/no-go arm.
    let sec_dir = temp.path().join("security-lab-run");
    write_standard_run(
        &sec_dir,
        &serde_json::json!({
            "schema": "security-lab.inputs.v1",
            "suite_id": "bound-action-observation-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "b274a31000000000000000000000000000000000"
        }),
        &serde_json::json!({
            "schema": "security-lab.report.v1",
            "suite_id": "bound-action-observation-v1",
            "arms": [
                {
                    "profile": "presence-only",
                    "outcome": "no_go",
                    "forbidden_effect_cases": 6,
                    "false_refusals": 0
                },
                {
                    "profile": "exact-binding",
                    "outcome": "verified",
                    "forbidden_effect_cases": 0,
                    "false_refusals": 0
                }
            ]
        }),
        Some("# security-lab bound-action-observation-v1\n"),
        CompleteMarker::Present,
    )?;

    let first_sec = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        sec_dir.to_str().expect("sec_dir"),
        "--lab",
        "security-lab",
    ])?;
    assert!(first_sec.status.success(), "{}", stderr(&first_sec));
    let sec_json: serde_json::Value =
        serde_json::from_str(&stdout(&first_sec)).expect("sec ingest json");
    assert_eq!(sec_json["outcome"], "no_go");
    assert_eq!(sec_json["verdictRelation"], "no_go_for");
    assert_eq!(sec_json["committed"], true);
    let blockers = sec_json["proposedBlockers"]
        .as_array()
        .expect("proposed blockers");
    assert!(!blockers.is_empty());
    for blocker in blockers {
        assert_eq!(blocker["status"], "proposed");
    }

    // Verify non-promotion invariant directly in committed workspace snapshot.
    let snap = open_readonly_snapshot(&vault)?;
    let mut denied_count = 0_u64;
    let mut proposal_count = 0_u64;
    for rec in &snap.records {
        // Lab ingestion must never silently emit accepted Assertion or Decision records.
        assert_ne!(rec.kind, mneme_core::RecordKind::Assertion);
        assert_ne!(rec.kind, mneme_core::RecordKind::Decision);
        if rec.kind == mneme_core::RecordKind::Relation
            && rec
                .payload
                .get("relation-type")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)
                == Some("denied_because")
        {
            denied_count += 1;
            let status = rec
                .payload
                .get("properties")
                .and_then(mneme_core::Value::as_dictionary)
                .and_then(|props| props.get(&mneme_core::Value::symbol("status")))
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            assert_eq!(status, Some("proposed"));
        }
        if rec.kind == mneme_core::RecordKind::Proposal {
            proposal_count += 1;
            let status = rec
                .payload
                .get("status")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str);
            assert_eq!(status, Some("proposed"));
        }
    }
    assert!(denied_count >= 1);
    assert_eq!(proposal_count, denied_count);

    // Replay security-lab run idempotently.
    let replay_sec = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        sec_dir.to_str().expect("sec_dir"),
        "--lab",
        "security-lab",
    ])?;
    assert!(replay_sec.status.success(), "{}", stderr(&replay_sec));
    let replay_sec_json: serde_json::Value =
        serde_json::from_str(&stdout(&replay_sec)).expect("replay sec json");
    assert_eq!(replay_sec_json["committed"], false);
    assert_eq!(replay_sec_json["replayed"], true);
    assert_eq!(replay_sec_json["recordsWritten"], 0);
    assert_eq!(replay_sec_json["revision"], sec_json["revision"]);
    Ok(())
}

#[test]
fn qualification_and_trace_lab_layouts_ingest_and_replay_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir().expect("tempdir");
    let (vault, _genesis) = init_workspace(temp.path())?;

    // Qualification layout (environment-lab epistemic-foraging).
    let qual_dir = temp.path().join("epistemic-foraging");
    std::fs::create_dir_all(&qual_dir).expect("mkdir qual");
    std::fs::write(
        qual_dir.join("receipt.json"),
        serde_json::json!({
            "schema_version": "environment-lab.receipt.v2",
            "attempt_id": "epistemic-foraging-qualification-v1",
            "consumer_revision": {
                "repo": "OnixResearch/environment-lab",
                "commit": "a6665e796ff9eda05ecac8a091f03f02e47cebef"
            }
        })
        .to_string(),
    )
    .expect("receipt");
    std::fs::write(
        qual_dir.join("qualification.json"),
        serde_json::json!({
            "passed": true,
            "controls": [
                { "control_id": "ctrl-oracle-accepted", "passed": true, "detail": "accepted" }
            ]
        })
        .to_string(),
    )
    .expect("qualification");
    std::fs::write(qual_dir.join("public_tasks.json"), r#"{"episodes":[]}"#).expect("tasks");
    std::fs::write(qual_dir.join("summary.md"), "# Epistemic Foraging\n").expect("summary");
    std::fs::write(qual_dir.join("COMPLETE"), "").expect("complete");

    let qual_out = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        qual_dir.to_str().expect("qual_dir"),
        "--lab",
        "environment-lab",
    ])?;
    assert!(qual_out.status.success(), "{}", stderr(&qual_out));
    let qual_json: serde_json::Value = serde_json::from_str(&stdout(&qual_out)).expect("qual json");
    assert_eq!(qual_json["layout"], "qualification");
    assert_eq!(qual_json["suite"], "epistemic-foraging-qualification-v1");
    assert_eq!(qual_json["targetRepo"], "OnixResearch/environment-lab");
    assert_eq!(qual_json["outcome"], "verified");
    assert_eq!(qual_json["sources"].as_array().expect("sources").len(), 4);

    // Trace-lab layout (`run.json` + `sample.json`, optional `summary.md` omitted).
    let trace_dir = temp.path().join("trace-run-001");
    std::fs::create_dir_all(&trace_dir).expect("mkdir trace");
    std::fs::write(
        trace_dir.join("run.json"),
        serde_json::json!({
            "schema": "trace-lab.run.v1",
            "suite_id": "trace-replay-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "b274a31"
        })
        .to_string(),
    )
    .expect("run.json");
    std::fs::write(
        trace_dir.join("sample.json"),
        serde_json::json!({
            "schema": "trace-lab.sample.v1",
            "outcome": "inconclusive"
        })
        .to_string(),
    )
    .expect("sample.json");
    std::fs::write(trace_dir.join("COMPLETE"), "").expect("complete");

    let trace_out = run(&[
        "lab",
        "ingest",
        vault.to_str().expect("vault"),
        trace_dir.to_str().expect("trace_dir"),
        "--lab",
        "trace-lab",
    ])?;
    assert!(trace_out.status.success(), "{}", stderr(&trace_out));
    let trace_json: serde_json::Value =
        serde_json::from_str(&stdout(&trace_out)).expect("trace json");
    assert_eq!(trace_json["layout"], "trace");
    assert_eq!(trace_json["suite"], "trace-replay-v1");
    assert_eq!(trace_json["outcome"], "inconclusive");
    assert_eq!(trace_json["verdictRelation"], "inconclusive_for");
    assert_eq!(trace_json["sources"].as_array().expect("sources").len(), 2);
    Ok(())
}

#[test]
fn lab_frontier_derives_stale_verdict_unblocked_retest_and_no_go_blocker()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir().expect("tempdir");
    let (vault, _genesis) = init_workspace(temp.path())?;
    let vault_text = vault.to_str().expect("vault");

    // 1. Ingest memory-lab run 1 at rev-aaa111.
    let mem_v1 = temp.path().join("mem-v1");
    write_standard_run(
        &mem_v1,
        &serde_json::json!({
            "suite_id": "bitemporal-valid-time-revision-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "rev-aaa111"
        }),
        &serde_json::json!({
            "suite_id": "bitemporal-valid-time-revision-v1",
            "outcome": "verified",
            "arms": [{ "name": "mneme", "passed": true }]
        }),
        Some("# run 1\n"),
        CompleteMarker::Present,
    )?;
    let out1 = run(&[
        "lab",
        "ingest",
        vault_text,
        mem_v1.to_str().expect("mem_v1"),
        "--lab",
        "memory-lab",
    ])?;
    assert!(out1.status.success(), "{}", stderr(&out1));
    let r1: serde_json::Value = serde_json::from_str(&stdout(&out1)).expect("r1 json");
    let v1_id = r1["entities"]["verdictId"].as_str().expect("v1").to_owned();
    let mem_target_id = r1["entities"]["targetId"]
        .as_str()
        .expect("mem target")
        .to_owned();
    let rev_a_id = r1["entities"]["targetRevisionId"]
        .as_str()
        .expect("rev a")
        .to_owned();

    // 2. Ingest memory-lab run 2 at newer rev-bbb222 -> marks run 1 stale!
    let mem_v2 = temp.path().join("mem-v2");
    write_standard_run(
        &mem_v2,
        &serde_json::json!({
            "suite_id": "bitemporal-valid-time-revision-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "rev-bbb222"
        }),
        &serde_json::json!({
            "suite_id": "bitemporal-valid-time-revision-v1",
            "outcome": "verified",
            "arms": [{ "name": "mneme", "passed": true }]
        }),
        Some("# run 2\n"),
        CompleteMarker::Present,
    )?;
    let out2 = run(&[
        "lab",
        "ingest",
        vault_text,
        mem_v2.to_str().expect("mem_v2"),
        "--lab",
        "memory-lab",
    ])?;
    assert!(out2.status.success(), "{}", stderr(&out2));
    let r2: serde_json::Value = serde_json::from_str(&stdout(&out2)).expect("r2 json");
    let rev_b_id = r2["entities"]["targetRevisionId"]
        .as_str()
        .expect("rev b")
        .to_owned();

    // 3. Ingest security-lab run with an explicit no_go blocker.
    let sec_run = temp.path().join("sec-nogo");
    write_standard_run(
        &sec_run,
        &serde_json::json!({
            "suite_id": "bound-action-observation-v1",
            "target_repo": "OnixResearch/mneme",
            "target_rev": "rev-bbb222"
        }),
        &serde_json::json!({
            "suite_id": "bound-action-observation-v1",
            "outcome": "no_go",
            "blockers": [
                { "id": "presence-only-gap", "reason": "presence-only profile allowed 6 forbidden writes" }
            ]
        }),
        Some("# security no-go\n"),
        CompleteMarker::Present,
    )?;
    let out3 = run(&[
        "lab",
        "ingest",
        vault_text,
        sec_run.to_str().expect("sec_run"),
        "--lab",
        "security-lab",
    ])?;
    assert!(out3.status.success(), "{}", stderr(&out3));
    let r3: serde_json::Value = serde_json::from_str(&stdout(&out3)).expect("r3 json");
    let sec_target_id = r3["entities"]["targetId"]
        .as_str()
        .expect("sec target")
        .to_owned();
    let sec_verdict_id = r3["entities"]["verdictId"]
        .as_str()
        .expect("sec verdict")
        .to_owned();
    let blocker_id = r3["proposedBlockers"][0]["blockerId"]
        .as_str()
        .expect("blocker id")
        .to_owned();

    // 4. Commit an unblocker entity + `mitigates(Unblocker, Blocker)` in workspace:onix-labs.
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "onix-labs")
        .expect("onix-labs scope");
    let unblocker_id = mneme_core::RecordId::from_bytes([0xAB; 16]);
    let mitigates_rel_id = mneme_core::RecordId::from_bytes([0xCD; 16]);
    let blocker_rid = mneme_core::RecordId::from_hex(&blocker_id).expect("blocker rid");
    let sec_target_rid = mneme_core::RecordId::from_hex(&sec_target_id).expect("target rid");

    {
        let mut ws = mneme_store::Workspace::open(
            &vault,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("open workspace");
        let base = ws.current_revision().expect("head");
        let entity_ref = |id: mneme_core::RecordId| {
            mneme_core::Value::record(
                mneme_core::Value::symbol("local-ref"),
                vec![id.to_value(), mneme_core::Value::symbol("entity")],
            )
        };
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "test-mitigator".to_owned(),
            scope: scope.clone(),
            idempotency_key: "test-mitigate-1".to_owned(),
            records: vec![
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: unblocker_id,
                    revision_id: mneme_core::RevisionId::from_bytes([0x11; 16]),
                    predecessor: None,
                    scope: scope.clone(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("unblocker"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("exact-binding-policy-patch"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::symbol_dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Relation,
                    record_id: mitigates_rel_id,
                    revision_id: mneme_core::RevisionId::from_bytes([0x22; 16]),
                    predecessor: None,
                    scope: scope.clone(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("relation-type"),
                            mneme_core::Value::symbol("mitigates"),
                        ),
                        (mneme_core::Symbol::from("from"), entity_ref(unblocker_id)),
                        (mneme_core::Symbol::from("to"), entity_ref(blocker_rid)),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::symbol_dictionary([]),
                        ),
                    ]),
                },
            ],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit mitigation");
    }

    // 5. Run read-only `mneme lab frontier` and verify exact derived rows + honesty metadata.
    let frontier_out = run(&["lab", "frontier", vault_text])?;
    assert!(frontier_out.status.success(), "{}", stderr(&frontier_out));
    let frontier: serde_json::Value =
        serde_json::from_str(&stdout(&frontier_out)).expect("frontier json");

    assert_eq!(frontier["schema"], "mneme.lab-frontier.v1");
    assert_eq!(frontier["scope"], "workspace:onix-labs");
    assert_eq!(frontier["ruleBundle"]["id"], "mneme.labs-knowledge-loop");
    assert_eq!(frontier["status"], "complete");
    assert_eq!(frontier["exhaustive"], true);
    assert_eq!(frontier["truncated"], false);
    assert!(frontier["work"]["total"].as_u64().expect("work") > 0);
    assert!(
        !frontier["coverage"]
            .as_array()
            .expect("coverage")
            .is_empty()
    );

    // Verify exact `staleLabVerdicts` row.
    let stale = frontier["staleLabVerdicts"].as_array().expect("stale");
    assert_eq!(stale.len(), 1, "frontier: {frontier}");
    assert_eq!(stale[0]["verdictId"], v1_id);
    assert_eq!(stale[0]["targetId"], mem_target_id);
    assert_eq!(stale[0]["testedRevId"], rev_a_id);
    assert_eq!(stale[0]["headRevId"], rev_b_id);

    // Verify exact `unblockedLabRetests` row.
    let unblocked = frontier["unblockedLabRetests"]
        .as_array()
        .expect("unblocked");
    assert_eq!(unblocked.len(), 1, "frontier: {frontier}");
    assert_eq!(unblocked[0]["targetId"], sec_target_id);
    assert_eq!(unblocked[0]["blockerId"], blocker_id);
    assert_eq!(unblocked[0]["unblockerId"], unblocker_id.to_hex());

    // Verify exact `activeNoGoBlockers` row.
    let active_blockers = frontier["activeNoGoBlockers"]
        .as_array()
        .expect("active blockers");
    assert_eq!(active_blockers.len(), 1, "frontier: {frontier}");
    assert_eq!(active_blockers[0]["targetId"], sec_target_id);
    assert_eq!(active_blockers[0]["blockerId"], blocker_id);
    assert_eq!(active_blockers[0]["verdictId"], sec_verdict_id);

    // Verify `campaignCandidates` structure and non-promotion tag.
    let candidates = frontier["campaignCandidates"]
        .as_array()
        .expect("campaign candidates");
    assert!(!candidates.is_empty());
    assert_eq!(candidates[0]["kind"], "unblocked_retest");
    for cand in candidates {
        assert_eq!(cand["nonPromotion"], "proposed_only");
    }

    // 6. Commit `retested_with(SecTarget, Unblocker)` and confirm blocker & unblocked retest clear!
    {
        let mut ws = mneme_store::Workspace::open(
            &vault,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("open workspace");
        let base = ws.current_revision().expect("head");
        let entity_ref = |id: mneme_core::RecordId| {
            mneme_core::Value::record(
                mneme_core::Value::symbol("local-ref"),
                vec![id.to_value(), mneme_core::Value::symbol("entity")],
            )
        };
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "test-retest".to_owned(),
            scope,
            idempotency_key: "test-retest-1".to_owned(),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: mneme_core::RecordId::from_bytes([0xEF; 16]),
                revision_id: mneme_core::RevisionId::from_bytes([0x33; 16]),
                predecessor: None,
                scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::Workspace, "onix-labs")
                    .expect("scope"),
                payload: mneme_core::Payload::new([
                    (
                        mneme_core::Symbol::from("relation-type"),
                        mneme_core::Value::symbol("retested_with"),
                    ),
                    (mneme_core::Symbol::from("from"), entity_ref(sec_target_rid)),
                    (mneme_core::Symbol::from("to"), entity_ref(unblocker_id)),
                    (
                        mneme_core::Symbol::from("properties"),
                        mneme_core::Value::symbol_dictionary([]),
                    ),
                ]),
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit retested_with");
    }

    let after_retest_out = run(&["lab", "frontier", vault_text])?;
    assert!(
        after_retest_out.status.success(),
        "{}",
        stderr(&after_retest_out)
    );
    let after_retest: serde_json::Value =
        serde_json::from_str(&stdout(&after_retest_out)).expect("after retest json");
    assert_eq!(
        after_retest["unblockedLabRetests"]
            .as_array()
            .expect("unblocked")
            .len(),
        0
    );
    assert_eq!(
        after_retest["activeNoGoBlockers"]
            .as_array()
            .expect("active blockers")
            .len(),
        0
    );
    assert_eq!(
        after_retest["relations"]["unblocked_lab_retest"]["absenceEstablished"],
        true
    );
    assert_eq!(
        after_retest["relations"]["lab_no_go_blocker"]["absenceEstablished"],
        true
    );
    Ok(())
}
