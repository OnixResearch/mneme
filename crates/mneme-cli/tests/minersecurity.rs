//! Security regression tests for external miner `filePath` containment,
//! `O_NOFOLLOW | O_NONBLOCK`, bounded byte budgets, and seek-and-read quote verification.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn write_proposal_miner(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let script = "#!/bin/sh\nset -eu\nreq=$(cat)\nbase=$(printf '%s' \"$req\" | sed -n 's/.*\"baseRevision\":\"\\([^\"]*\\)\".*/\\1/p')\nsed \"s/__BASE__/$base/g\" \"$1\"\n";
    std::fs::write(&path, script).expect("write fixture miner");
    let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod +x");
    path
}

fn write_file_blob_proposal(
    dir: &std::path::Path,
    name: &str,
    file_path: &str,
    records: Vec<serde_json::Value>,
) -> std::path::PathBuf {
    let proposal = serde_json::json!({
        "format": "mneme.miner-proposal",
        "version": 1,
        "minerId": "sec-miner",
        "minerVersion": "0.1.0",
        "baseRevision": "__BASE__",
        "newCursor": "cursor-sec-1",
        "records": records,
        "sourceBlobs": [
            {
                "filePath": file_path,
                "mediaType": "text/plain"
            }
        ],
        "diagnostics": []
    });
    let path = dir.join(name);
    std::fs::write(
        &path,
        serde_json::to_string(&proposal).expect("serialize proposal"),
    )
    .expect("write proposal");
    path
}

fn build_quoted_records(
    scope: &mneme_core::ScopeId,
    source_bytes: &[u8],
    quote: &str,
    start: u64,
) -> Vec<serde_json::Value> {
    let ts = mneme_core::RecordedTime::new(
        mneme_core::Timestamp::parse("2026-11-26T00:00:00Z").expect("ts"),
        1,
    );
    let digest = mneme_core::ContentDigest::of_source_bytes(source_bytes);
    let source_id = mneme_core::RecordId::from_bytes([40_u8; 16]);
    let entity_id = mneme_core::RecordId::from_bytes([41_u8; 16]);
    let assertion_id = mneme_core::RecordId::from_bytes([42_u8; 16]);
    let evidence_id = mneme_core::RecordId::from_bytes([43_u8; 16]);

    let entity = mneme_core::RecordEnvelope {
        schema_version: 5,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: mneme_core::RevisionId::from_bytes([51_u8; 16]),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("note"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string("bounded-target"),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    };

    let retained = mneme_core::RetainedSource::new(digest, source_bytes.len() as u64, "text/plain")
        .expect("retained");
    let source = mneme_core::RecordEnvelope {
        schema_version: 5,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: source_id,
        revision_id: mneme_core::RevisionId::from_bytes([50_u8; 16]),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("content"),
                mneme_core::SourceContent::Retained(retained).to_value(),
            ),
            (
                mneme_core::Symbol::from("acquisition"),
                mneme_core::Acquisition::Imported.to_value(),
            ),
        ]),
    };

    let assertion = mneme_core::RecordEnvelope {
        schema_version: 5,
        kind: mneme_core::RecordKind::Assertion,
        record_id: assertion_id,
        revision_id: mneme_core::RevisionId::from_bytes([52_u8; 16]),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("subject"),
                mneme_core::Reference::Local {
                    target: entity_id,
                    kind: mneme_core::RecordKind::Entity,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::symbol("claims"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::string("bounded-seek-read"),
            ),
            (
                mneme_core::Symbol::from("stance"),
                mneme_core::Value::symbol("affirm"),
            ),
            (
                mneme_core::Symbol::from("lifecycle"),
                mneme_core::Value::symbol("proposed"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("model-extraction"),
            ),
            (
                mneme_core::Symbol::from("asserted-by"),
                mneme_core::Value::string("sec-miner"),
            ),
            (
                mneme_core::Symbol::from("valid-time"),
                mneme_core::ValidTime::Unknown.to_value(),
            ),
            (
                mneme_core::Symbol::from("evidence"),
                mneme_core::Value::set([mneme_core::Reference::Local {
                    target: evidence_id,
                    kind: mneme_core::RecordKind::Evidence,
                }
                .to_value()]),
            ),
        ]),
    };

    let end = start + (quote.len() as u64) - 1;
    let span = mneme_core::SourceSpan::new(start, end).expect("span");
    let evidence = mneme_core::RecordEnvelope {
        schema_version: 5,
        kind: mneme_core::RecordKind::Evidence,
        record_id: evidence_id,
        revision_id: mneme_core::RevisionId::from_bytes([53_u8; 16]),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("assertion"),
                mneme_core::Reference::Local {
                    target: assertion_id,
                    kind: mneme_core::RecordKind::Assertion,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("source"),
                mneme_core::Reference::Local {
                    target: source_id,
                    kind: mneme_core::RecordKind::SourceRevision,
                }
                .to_value(),
            ),
            (mneme_core::Symbol::from("span"), span.to_value()),
            (
                mneme_core::Symbol::from("relation"),
                mneme_core::Value::symbol("supports"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("model-extraction"),
            ),
            (
                mneme_core::Symbol::from("ancestry"),
                mneme_core::Value::set([mneme_core::Reference::Local {
                    target: source_id,
                    kind: mneme_core::RecordKind::SourceRevision,
                }
                .to_value()]),
            ),
            (
                mneme_core::Symbol::from("quote"),
                mneme_core::Value::string(quote.to_owned()),
            ),
        ]),
    };

    [entity, source, assertion, evidence]
        .into_iter()
        .map(|rec| mneme_core::encode_value(&rec.to_value()))
        .collect()
}

#[test]
fn miner_refuses_escape_traversal_symlink_fifo_and_oversized_files() {
    let temp = tempfile::tempdir().expect("tempdir");
    let workspace_root = temp.path().join("workspace");
    let root_text = workspace_root.to_str().expect("utf8");

    let init = run_mneme(&["workspace", "init", root_text]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let working_dir = workspace_root.join("working");
    std::fs::create_dir_all(&working_dir).expect("create working");

    // Secret file outside allowed roots + simulated sync private key inside workspace root.
    let secret_outside = temp.path().join("outside-secret.txt");
    std::fs::write(&secret_outside, b"SSH_PRIVATE_KEY_MATERIAL").expect("write outside secret");
    let sync_dir = workspace_root.join("sync");
    std::fs::create_dir_all(&sync_dir).expect("create sync");
    let identity_key = sync_dir.join("identity.key");
    std::fs::write(&identity_key, b"00112233445566778899aabbccddeeff").expect("write key");

    let miner = write_proposal_miner(temp.path(), "miner.sh");
    let miner_str = miner.to_str().expect("utf8");

    // 1. Direct external file exfiltration fails closed.
    let prop_outside = write_file_blob_proposal(
        temp.path(),
        "outside.json",
        secret_outside.to_str().expect("utf8"),
        vec![],
    );
    let out_outside = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_outside.to_str().expect("utf8"),
    ]);
    assert!(
        !out_outside.status.success(),
        "external filePath outside allowed roots must fail closed"
    );

    // 2. Exfiltrating workspace/sync/identity.key (outside working/) fails closed.
    let prop_key = write_file_blob_proposal(
        temp.path(),
        "identity-key.json",
        identity_key.to_str().expect("utf8"),
        vec![],
    );
    let out_key = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_key.to_str().expect("utf8"),
    ]);
    assert!(
        !out_key.status.success(),
        "workspace sync/identity.key must not be readable by miner"
    );

    // 3. Parent directory (`..`) traversal escaping working/ fails closed.
    let traversal_path = format!("{}/../sync/identity.key", working_dir.display());
    let prop_trav = write_file_blob_proposal(temp.path(), "trav.json", &traversal_path, vec![]);
    let out_trav = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_trav.to_str().expect("utf8"),
    ]);
    assert!(
        !out_trav.status.success(),
        "parent traversal filePath must fail closed"
    );

    // 4. Symlink inside working/ pointing to secret outside fails closed (O_NOFOLLOW).
    let symlink_path = working_dir.join("escape-link.txt");
    std::os::unix::fs::symlink(&secret_outside, &symlink_path).expect("create symlink");
    let prop_sym = write_file_blob_proposal(
        temp.path(),
        "symlink.json",
        symlink_path.to_str().expect("utf8"),
        vec![],
    );
    let out_sym = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_sym.to_str().expect("utf8"),
    ]);
    assert!(
        !out_sym.status.success(),
        "symlink inside working/ must fail closed"
    );

    // 5. FIFO inside working/ fails closed immediately without hanging (O_NONBLOCK).
    let fifo_path = working_dir.join("hang.fifo");
    let mkfifo = std::process::Command::new("mkfifo")
        .arg(&fifo_path)
        .status()
        .expect("mkfifo");
    assert!(mkfifo.success());
    let prop_fifo = write_file_blob_proposal(
        temp.path(),
        "fifo.json",
        fifo_path.to_str().expect("utf8"),
        vec![],
    );
    let out_fifo = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--max-wall-clock-ms",
        "5000",
        "--",
        prop_fifo.to_str().expect("utf8"),
    ]);
    assert!(
        !out_fifo.status.success(),
        "FIFO inside working/ must fail closed without hanging"
    );

    // 6. Oversized regular file inside working/ fails closed against --max-bytes.
    let big_file = working_dir.join("oversized.txt");
    std::fs::write(&big_file, vec![b'X'; 4096]).expect("write big file");
    let prop_big = write_file_blob_proposal(
        temp.path(),
        "oversized.json",
        big_file.to_str().expect("utf8"),
        vec![],
    );
    let out_big = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--max-bytes",
        "2048",
        "--",
        prop_big.to_str().expect("utf8"),
    ]);
    assert!(
        !out_big.status.success(),
        "filePath exceeding --max-bytes must fail closed"
    );
}

#[test]
fn miner_accepts_contained_file_in_working_and_explicit_allow_file_root_with_bounded_quote() {
    let temp = tempfile::tempdir().expect("tempdir");
    let workspace_root = temp.path().join("workspace");
    let root_text = workspace_root.to_str().expect("utf8");
    let init = run_mneme(&["workspace", "init", root_text]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let extra_root = temp.path().join("allowed-external");
    std::fs::create_dir_all(&extra_root).expect("create extra root");
    let external_file = extra_root.join("report.txt");
    let content = b"Prefix bytes... VERBATIM_SPAN_OK ...trailing bytes";
    std::fs::write(&external_file, content).expect("write report");

    let scope =
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("valid scope");
    let quote = "VERBATIM_SPAN_OK";
    let start = content
        .windows(quote.len())
        .position(|window| window == quote.as_bytes())
        .expect("quote position") as u64;
    let records = build_quoted_records(&scope, content, quote, start);

    let miner = write_proposal_miner(temp.path(), "miner.sh");
    let miner_str = miner.to_str().expect("utf8");
    let proposal = write_file_blob_proposal(
        temp.path(),
        "allowed.json",
        external_file.to_str().expect("utf8"),
        records,
    );

    // Without --allow-file-root it fails closed.
    let denied = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        proposal.to_str().expect("utf8"),
    ]);
    assert!(
        !denied.status.success(),
        "file outside working/ must require explicit --allow-file-root"
    );

    // With explicit --allow-file-root it succeeds and verifies verbatim quote via seek+read.
    let allowed = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--allow-file-root",
        extra_root.to_str().expect("utf8"),
        "--",
        proposal.to_str().expect("utf8"),
    ]);
    assert!(
        allowed.status.success(),
        "explicit --allow-file-root should succeed: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    let summary: serde_json::Value =
        serde_json::from_slice(&allowed.stdout).expect("parse miner stdout JSON");
    assert_eq!(summary["committed"], serde_json::Value::Bool(true));
    assert_eq!(summary["sourceBlobCount"], serde_json::json!(1));
}
