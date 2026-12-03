//! Security regression tests for external miner `filePath` containment,
//! `O_NOFOLLOW | O_NONBLOCK`, bounded byte budgets, and seek-and-read quote verification.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

/// Fixtures fail the test through `?`; no fixture path panics on I/O errors.
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const ENTITY_RECORD_ID: mneme_core::RecordId = mneme_core::RecordId::from_bytes([41_u8; 16]);
const SOURCE_RECORD_ID: mneme_core::RecordId = mneme_core::RecordId::from_bytes([40_u8; 16]);
const ASSERTION_RECORD_ID: mneme_core::RecordId = mneme_core::RecordId::from_bytes([42_u8; 16]);
const EVIDENCE_RECORD_ID: mneme_core::RecordId = mneme_core::RecordId::from_bytes([43_u8; 16]);

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
}

fn write_proposal_miner(dir: &std::path::Path, name: &str) -> TestResult<std::path::PathBuf> {
    let path = dir.join(name);
    let script = "#!/bin/sh\nset -eu\nreq=$(cat)\nbase=$(printf '%s' \"$req\" | sed -n 's/.*\"baseRevision\":\"\\([^\"]*\\)\".*/\\1/p')\nsed \"s/__BASE__/$base/g\" \"$1\"\n";
    std::fs::write(&path, script)?;
    let mut permissions = std::fs::metadata(&path)?.permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&path, permissions)?;
    Ok(path)
}

/// Fixture inputs for one miner proposal that streams a `filePath` source blob.
struct FileBlobProposal<'a> {
    /// File name of the generated proposal JSON.
    name: &'a str,
    /// Miner `filePath` the runner is asked to stream.
    file_path: &'a str,
    /// Encoded records attached to the proposal.
    records: Vec<serde_json::Value>,
}

fn write_file_blob_proposal(
    dir: &std::path::Path,
    proposal: FileBlobProposal<'_>,
) -> TestResult<std::path::PathBuf> {
    let FileBlobProposal {
        name,
        file_path,
        records,
    } = proposal;
    assert!(
        !file_path.is_empty(),
        "the fixture must name an explicit miner filePath"
    );
    let record_count = records.len();
    let body = serde_json::json!({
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
    assert_eq!(
        body["records"].as_array().map(Vec::len),
        Some(record_count),
        "the fixture proposal must retain every supplied record"
    );
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string(&body)?)?;
    Ok(path)
}

/// Inclusive span covering exactly the `quote` bytes that start at `start`.
fn quoted_span(start: u64, quote: &str) -> TestResult<mneme_core::SourceSpan> {
    assert!(
        !quote.is_empty(),
        "a verbatim quote fixture must cover at least one byte"
    );
    let quote_len = u64::try_from(quote.len())?;
    let end = start
        .checked_add(quote_len)
        .and_then(|span_end| span_end.checked_sub(1))
        .ok_or("quoted span end overflows u64")?;
    let span = mneme_core::SourceSpan::new(start, end)?;
    assert_eq!(
        span.length(),
        Some(quote_len),
        "the span must cover exactly the quote bytes"
    );
    Ok(span)
}

fn record_time() -> TestResult<mneme_core::RecordedTime> {
    Ok(mneme_core::RecordedTime::new(
        mneme_core::Timestamp::parse("2026-11-26T00:00:00Z")?,
        1,
    ))
}

/// Identity, revision, and payload for one quoted-fixture record.
struct RecordSeed<'a> {
    kind: mneme_core::RecordKind,
    record_id: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    scope: &'a mneme_core::ScopeId,
    recorded: mneme_core::RecordedTime,
    payload: mneme_core::Payload,
}

fn record_envelope(seed: RecordSeed<'_>) -> mneme_core::RecordEnvelope {
    mneme_core::RecordEnvelope {
        schema_version: 5,
        kind: seed.kind,
        record_id: seed.record_id,
        revision_id: seed.revision,
        predecessor: None,
        scope: seed.scope.clone(),
        recorded: seed.recorded,
        payload: seed.payload,
    }
}

fn entity_record(
    scope: &mneme_core::ScopeId,
    recorded: mneme_core::RecordedTime,
) -> mneme_core::RecordEnvelope {
    record_envelope(RecordSeed {
        kind: mneme_core::RecordKind::Entity,
        record_id: ENTITY_RECORD_ID,
        revision: mneme_core::RevisionId::from_bytes([51_u8; 16]),
        scope,
        recorded,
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
    })
}

fn source_record(
    scope: &mneme_core::ScopeId,
    recorded: mneme_core::RecordedTime,
    digest: mneme_core::ContentDigest,
    source_bytes: u64,
) -> TestResult<mneme_core::RecordEnvelope> {
    let retained = mneme_core::RetainedSource::new(digest, source_bytes, "text/plain")?;
    assert_eq!(
        retained.digest(),
        digest,
        "retained content must keep the fixture digest"
    );
    assert_eq!(
        retained.byte_length(),
        source_bytes,
        "retained content must keep the fixture byte length"
    );
    Ok(record_envelope(RecordSeed {
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: SOURCE_RECORD_ID,
        revision: mneme_core::RevisionId::from_bytes([50_u8; 16]),
        scope,
        recorded,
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
    }))
}

fn assertion_record(
    scope: &mneme_core::ScopeId,
    recorded: mneme_core::RecordedTime,
) -> mneme_core::RecordEnvelope {
    record_envelope(RecordSeed {
        kind: mneme_core::RecordKind::Assertion,
        record_id: ASSERTION_RECORD_ID,
        revision: mneme_core::RevisionId::from_bytes([52_u8; 16]),
        scope,
        recorded,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("subject"),
                mneme_core::Reference::Local {
                    target: ENTITY_RECORD_ID,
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
                    target: EVIDENCE_RECORD_ID,
                    kind: mneme_core::RecordKind::Evidence,
                }
                .to_value()]),
            ),
        ]),
    })
}

fn evidence_record(
    scope: &mneme_core::ScopeId,
    recorded: mneme_core::RecordedTime,
    span: mneme_core::SourceSpan,
    quote: &str,
) -> mneme_core::RecordEnvelope {
    record_envelope(RecordSeed {
        kind: mneme_core::RecordKind::Evidence,
        record_id: EVIDENCE_RECORD_ID,
        revision: mneme_core::RevisionId::from_bytes([53_u8; 16]),
        scope,
        recorded,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("assertion"),
                mneme_core::Reference::Local {
                    target: ASSERTION_RECORD_ID,
                    kind: mneme_core::RecordKind::Assertion,
                }
                .to_value(),
            ),
            (
                mneme_core::Symbol::from("source"),
                mneme_core::Reference::Local {
                    target: SOURCE_RECORD_ID,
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
                    target: SOURCE_RECORD_ID,
                    kind: mneme_core::RecordKind::SourceRevision,
                }
                .to_value()]),
            ),
            (
                mneme_core::Symbol::from("quote"),
                mneme_core::Value::string(quote.to_owned()),
            ),
        ]),
    })
}

fn build_quoted_records(
    scope: &mneme_core::ScopeId,
    source_bytes: &[u8],
    quote: &str,
    start: u64,
) -> TestResult<Vec<serde_json::Value>> {
    let recorded = record_time()?;
    let span = quoted_span(start, quote)?;
    let digest = mneme_core::ContentDigest::of_source_bytes(source_bytes);
    let source_len = u64::try_from(source_bytes.len())?;
    let records = [
        entity_record(scope, recorded),
        source_record(scope, recorded, digest, source_len)?,
        assertion_record(scope, recorded),
        evidence_record(scope, recorded, span, quote),
    ];
    assert!(
        records.iter().all(|record| record.scope == *scope),
        "every fixture record must carry the requested scope"
    );
    assert!(
        records.iter().all(|record| record.recorded == recorded),
        "every fixture record must share one recorded time"
    );
    Ok(records
        .iter()
        .map(|record| mneme_core::encode_value(&record.to_value()))
        .collect())
}

#[test]
fn miner_refuses_escape_traversal_symlink_fifo_and_oversized_files() -> TestResult {
    let temp = tempfile::tempdir()?;
    let workspace_root = temp.path().join("workspace");
    let root_text = workspace_root
        .to_str()
        .ok_or("workspace root path must be UTF-8")?;

    let init = run_mneme(&["workspace", "init", root_text])?;
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let working_dir = workspace_root.join("working");
    std::fs::create_dir_all(&working_dir)?;

    // Secret file outside allowed roots + simulated sync private key inside workspace root.
    let secret_outside = temp.path().join("outside-secret.txt");
    std::fs::write(&secret_outside, b"SSH_PRIVATE_KEY_MATERIAL")?;
    let sync_dir = workspace_root.join("sync");
    std::fs::create_dir_all(&sync_dir)?;
    let identity_key = sync_dir.join("identity.key");
    std::fs::write(&identity_key, b"00112233445566778899aabbccddeeff")?;

    let miner = write_proposal_miner(temp.path(), "miner.sh")?;
    let miner_str = miner.to_str().ok_or("miner path must be UTF-8")?;

    // 1. Direct external file exfiltration fails closed.
    let prop_outside = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "outside.json",
            file_path: secret_outside
                .to_str()
                .ok_or("outside secret path must be UTF-8")?,
            records: vec![],
        },
    )?;
    let out_outside = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_outside.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        !out_outside.status.success(),
        "external filePath outside allowed roots must fail closed"
    );

    // 2. Exfiltrating workspace/sync/identity.key (outside working/) fails closed.
    let prop_key = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "identity-key.json",
            file_path: identity_key
                .to_str()
                .ok_or("identity key path must be UTF-8")?,
            records: vec![],
        },
    )?;
    let out_key = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_key.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        !out_key.status.success(),
        "workspace sync/identity.key must not be readable by miner"
    );

    // 3. Parent directory (`..`) traversal escaping working/ fails closed.
    let traversal_path = format!("{}/../sync/identity.key", working_dir.display());
    let prop_trav = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "trav.json",
            file_path: traversal_path.as_str(),
            records: vec![],
        },
    )?;
    let out_trav = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_trav.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        !out_trav.status.success(),
        "parent traversal filePath must fail closed"
    );

    // 4. Symlink inside working/ pointing to secret outside fails closed (O_NOFOLLOW).
    let symlink_path = working_dir.join("escape-link.txt");
    std::os::unix::fs::symlink(&secret_outside, &symlink_path)?;
    let prop_sym = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "symlink.json",
            file_path: symlink_path.to_str().ok_or("symlink path must be UTF-8")?,
            records: vec![],
        },
    )?;
    let out_sym = run_mneme(&[
        "miner",
        "run",
        root_text,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        prop_sym.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        !out_sym.status.success(),
        "symlink inside working/ must fail closed"
    );

    // 5. FIFO inside working/ fails closed immediately without hanging (O_NONBLOCK).
    let fifo_path = working_dir.join("hang.fifo");
    let mkfifo = std::process::Command::new("mkfifo")
        .arg(&fifo_path)
        .status()?;
    assert!(mkfifo.success());
    let prop_fifo = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "fifo.json",
            file_path: fifo_path.to_str().ok_or("fifo path must be UTF-8")?,
            records: vec![],
        },
    )?;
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
        prop_fifo.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        !out_fifo.status.success(),
        "FIFO inside working/ must fail closed without hanging"
    );

    // 6. Oversized regular file inside working/ fails closed against --max-bytes.
    let big_file = working_dir.join("oversized.txt");
    std::fs::write(&big_file, vec![b'X'; 4096])?;
    let prop_big = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "oversized.json",
            file_path: big_file.to_str().ok_or("oversized path must be UTF-8")?,
            records: vec![],
        },
    )?;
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
        prop_big.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        !out_big.status.success(),
        "filePath exceeding --max-bytes must fail closed"
    );
    Ok(())
}

#[test]
fn miner_accepts_contained_file_in_working_and_explicit_allow_file_root_with_bounded_quote()
-> TestResult {
    let temp = tempfile::tempdir()?;
    let workspace_root = temp.path().join("workspace");
    let root_text = workspace_root
        .to_str()
        .ok_or("workspace root path must be UTF-8")?;
    let init = run_mneme(&["workspace", "init", root_text])?;
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let extra_root = temp.path().join("allowed-external");
    std::fs::create_dir_all(&extra_root)?;
    let external_file = extra_root.join("report.txt");
    let content = b"Prefix bytes... VERBATIM_SPAN_OK ...trailing bytes";
    std::fs::write(&external_file, content)?;

    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")?;
    let quote = "VERBATIM_SPAN_OK";
    let start = content
        .windows(quote.len())
        .position(|window| window == quote.as_bytes())
        .ok_or("quote must occur in the fixture content")?;
    let records = build_quoted_records(&scope, content, quote, u64::try_from(start)?)?;

    let miner = write_proposal_miner(temp.path(), "miner.sh")?;
    let miner_str = miner.to_str().ok_or("miner path must be UTF-8")?;
    let proposal = write_file_blob_proposal(
        temp.path(),
        FileBlobProposal {
            name: "allowed.json",
            file_path: external_file
                .to_str()
                .ok_or("external file path must be UTF-8")?,
            records,
        },
    )?;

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
        proposal.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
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
        extra_root
            .to_str()
            .ok_or("allow-file-root path must be UTF-8")?,
        "--",
        proposal.to_str().ok_or("proposal path must be UTF-8")?,
    ])?;
    assert!(
        allowed.status.success(),
        "explicit --allow-file-root should succeed: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    let summary: serde_json::Value = serde_json::from_slice(&allowed.stdout)?;
    assert_eq!(summary["committed"], serde_json::Value::Bool(true));
    assert_eq!(summary["sourceBlobCount"], serde_json::json!(1));
    Ok(())
}
