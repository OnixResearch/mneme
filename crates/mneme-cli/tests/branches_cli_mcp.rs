//! End-to-end tests for Wave 6/7 CoW epistemic memory branches, Memory PRs,
//! Wave 6 `RecallOptions` (BM25F/bitemporal/query-budget), and e-graph entity
//! resolution across `mneme` CLI, `mneme agent mcp`, and live `mnemed`.

use std::io::{BufRead as _, Read as _, Write as _};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const ALPHA: &str = "project:alpha";
const BETA: &str = "project:beta";
const VAULT: &str = "branch-test-vault";
const IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

fn fail(message: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    message.into().into()
}

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

fn mnemed_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mnemed")
}

fn run_mneme(args: &[&str]) -> TestResult<std::process::Output> {
    Ok(std::process::Command::new(mneme_bin())
        .args(args)
        .output()?)
}

fn scope(local: &str) -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        local,
    )?)
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn ts(rfc3339: &str) -> TestResult<mneme_core::Timestamp> {
    mneme_core::Timestamp::parse(rfc3339).map_err(|msg| fail(msg.to_owned()))
}

fn ws_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn open_ws(root: &std::path::Path) -> TestResult<mneme_store::Workspace> {
    Ok(mneme_store::Workspace::open(root, ws_config())?)
}

fn create_seeded_workspace(root: &std::path::Path) -> TestResult<mneme_core::RecordId> {
    let mut workspace = mneme_store::Workspace::create(root, ws_config())?;
    let alpha = scope("alpha")?;
    let entity = mneme_core::fixtures::entity();
    let entity_draft = mneme_store::RecordDraft {
        schema_version: entity.schema_version,
        kind: entity.kind,
        record_id: entity.record_id,
        revision_id: entity.revision_id,
        predecessor: entity.predecessor,
        scope: alpha.clone(),
        payload: entity.payload,
    };
    let (source, blob) = mneme_memory::build_source(
        rid(0x10),
        rev(0x10),
        &alpha,
        mneme_memory::SourceOptions {
            bytes: b"base architectural decision notes for project alpha",
            media_type: "text/plain",
            entity: Some(entity.record_id),
            path_hint: Some("base.txt"),
        },
    )?;
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    engine.commit(mneme_memory::Batch {
        actor: "seed-author".to_owned(),
        scope: alpha,
        idempotency_key: "seed-init".to_owned(),
        records: vec![entity_draft, source],
        source_blobs: vec![blob],
        publications: Vec::new(),
    })?;
    Ok(entity.record_id)
}

struct ClaimDraftInput<'a> {
    scope: &'a mneme_core::ScopeId,
    subject: mneme_core::RecordId,
    evidence_byte: u8,
    assertion_byte: u8,
    source_byte: u8,
    predicate: &'a str,
    value: &'a str,
    valid_time: mneme_core::ValidTime,
}

fn build_claim_drafts(input: &ClaimDraftInput<'_>) -> Vec<mneme_store::RecordDraft> {
    let ev = mneme_memory::build_evidence(
        rid(input.evidence_byte),
        rev(input.evidence_byte),
        input.scope,
        mneme_memory::EvidenceOptions {
            assertion: rid(input.assertion_byte),
            source: rid(input.source_byte),
            source_revision: rev(input.source_byte),
            span: None,
            anchor: Some(input.predicate),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let assertion = mneme_memory::build_proposed_assertion(
        rid(input.assertion_byte),
        rev(input.assertion_byte),
        input.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: input.subject,
            predicate: input.predicate,
            value: mneme_core::Value::string(input.value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "test-author",
            valid_time: input.valid_time,
            evidence: &[mneme_core::Reference::local(
                rid(input.evidence_byte),
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    vec![ev, assertion]
}

fn commit_parent_claim(
    root: &std::path::Path,
    key: &str,
    input: &ClaimDraftInput<'_>,
) -> TestResult {
    let mut workspace = open_ws(root)?;
    let drafts = build_claim_drafts(input);
    let mut engine = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    engine.commit(mneme_memory::Batch {
        actor: "parent-author".to_owned(),
        scope: input.scope.clone(),
        idempotency_key: key.to_owned(),
        records: drafts,
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })?;
    Ok(())
}

fn commit_branch_claim(
    root: &std::path::Path,
    branch_hex: &str,
    key: &str,
    input: &ClaimDraftInput<'_>,
) -> TestResult {
    let mut workspace = open_ws(root)?;
    let branch_id =
        mneme_store::BranchId::from_hex(branch_hex).ok_or_else(|| fail("invalid branch hex"))?;
    let drafts = build_claim_drafts(input);
    workspace.commit_on_branch(
        branch_id,
        mneme_store::BranchCommitCommand {
            actor: "branch-author".to_owned(),
            idempotency_key: key.to_owned(),
            records: drafts,
            source_blobs: Vec::new(),
        },
    )?;
    Ok(())
}

fn parse_json(bytes: &[u8]) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_slice(bytes)?)
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

#[test]
fn cli_branch_roundtrip_conflict_resolutions_rebase_and_abort() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let root_str = root.to_str().ok_or_else(|| fail("utf8 root"))?;
    let subject = create_seeded_workspace(&root)?;
    let alpha = scope("alpha")?;

    // 1. Create branch via CLI.
    let created_out = run_mneme(&[
        "branch",
        "create",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--name",
        "exp-dispute",
        "--actor",
        "cli-tester",
        "--purpose",
        "explore storage engine choice",
        "--json",
    ])?;
    assert!(
        created_out.status.success(),
        "create stderr: {}",
        String::from_utf8_lossy(&created_out.stderr)
    );
    let created = parse_json(&created_out.stdout)?;
    let branch_id = created["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("missing branchId"))?
        .to_owned();
    assert_eq!(created["branch"]["name"], "exp-dispute");
    assert_eq!(created["branch"]["scope"], ALPHA);
    assert_eq!(created["branch"]["state"], "open");
    assert_eq!(created["purpose"], "explore storage engine choice");

    // 2. Commit speculative assertion on branch.
    commit_branch_claim(
        &root,
        &branch_id,
        "br-claim-1",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x21,
            assertion_byte: 0x22,
            source_byte: 0x10,
            predicate: "storage_engine",
            value: "lsm-tree",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    // 3. List, inspect, and diff the open branch before parent diverges.
    let list_out = run_mneme(&[
        "branch",
        "list",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--json",
    ])?;
    assert!(list_out.status.success());
    let listed = parse_json(&list_out.stdout)?;
    assert_eq!(listed["totalCount"], 1);
    assert_eq!(listed["branches"][0]["branchId"], branch_id);

    let inspect_out = run_mneme(&[
        "branch",
        "inspect",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--json",
    ])?;
    assert!(inspect_out.status.success());
    let inspected = parse_json(&inspect_out.stdout)?;
    assert_eq!(inspected["diffSummary"]["added"], 2);
    assert_eq!(inspected["conflictCount"], 0);

    let diff_out = run_mneme(&[
        "branch",
        "diff",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--json",
    ])?;
    assert!(diff_out.status.success());
    let diffed = parse_json(&diff_out.stdout)?;
    assert_eq!(diffed["addedCount"], 2);
    assert_eq!(diffed["hasConflicts"], false);

    // 4. Commit a competing assertion on parent (`main`) for the same (subject, predicate).
    commit_parent_claim(
        &root,
        "parent-competing-1",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x31,
            assertion_byte: 0x32,
            source_byte: 0x10,
            predicate: "storage_engine",
            value: "btree",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    // 5. Diff now reports both stale-base and competing-assertion with deterministic conflictId.
    let diff_conflict_out = run_mneme(&[
        "branch",
        "diff",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--json",
    ])?;
    assert!(diff_conflict_out.status.success());
    let diff_conflict = parse_json(&diff_conflict_out.stdout)?;
    assert_eq!(diff_conflict["hasConflicts"], true);
    let conflicts = diff_conflict["conflicts"]
        .as_array()
        .ok_or_else(|| fail("conflicts array"))?;
    let competing = conflicts
        .iter()
        .find(|item| item["kind"] == "competing-assertion")
        .ok_or_else(|| fail(format!("missing competing-assertion in {diff_conflict}")))?;
    let competing_id = competing["conflictId"]
        .as_str()
        .ok_or_else(|| fail("missing conflictId"))?
        .to_owned();

    // 6. Merge WITHOUT `--resolution` MUST fail closed with non-zero exit and full conflict details.
    let refused_merge = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--actor",
        "cli-tester",
        "--json",
    ])?;
    assert!(!refused_merge.status.success());
    let refused_json = parse_json(&refused_merge.stdout)?;
    assert_eq!(refused_json["status"], "conflicted");
    assert_eq!(refused_json["merged"], false);
    assert!(
        refused_json["unresolvedConflictIds"]
            .as_array()
            .ok_or_else(|| fail("unresolved array"))?
            .iter()
            .any(|id| id == &competing_id)
    );

    // 7. Explicit `--resolution <id>=mark-disputed` merge succeeds and preserves both assertions as disputed.
    let resolution_arg = format!("{competing_id}=mark-disputed");
    let merged_out = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--actor",
        "cli-tester",
        "--resolution",
        &resolution_arg,
        "--json",
    ])?;
    assert!(
        merged_out.status.success(),
        "merge failed: stdout={} stderr={}",
        String::from_utf8_lossy(&merged_out.stdout),
        String::from_utf8_lossy(&merged_out.stderr)
    );
    let merged = parse_json(&merged_out.stdout)?;
    assert_eq!(merged["status"], "merged");
    assert_eq!(merged["merged"], true);
    assert_eq!(merged["policy"], "mark-disputed");
    let disputed_pairs = merged["disputedPairs"]
        .as_array()
        .ok_or_else(|| fail("disputedPairs"))?;
    assert_eq!(disputed_pairs.len(), 1);

    // Open-only list hides merged branch; `--include-closed` shows it.
    let list_open =
        parse_json(&run_mneme(&["branch", "list", "--workspace", root_str, "--json"])?.stdout)?;
    assert_eq!(list_open["totalCount"], 0);
    let list_all = parse_json(
        &run_mneme(&[
            "branch",
            "list",
            "--workspace",
            root_str,
            "--include-closed",
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(list_all["totalCount"], 1);
    assert_eq!(list_all["branches"][0]["state"], "merged");

    // 8. Verify explicit `take-branch` resolution works cleanly too.
    let take_created = parse_json(
        &run_mneme(&[
            "branch",
            "create",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--name",
            "exp-take-branch",
            "--json",
        ])?
        .stdout,
    )?;
    let take_id = take_created["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("take_id"))?
        .to_owned();
    commit_branch_claim(
        &root,
        &take_id,
        "br-take-1",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x41,
            assertion_byte: 0x42,
            source_byte: 0x10,
            predicate: "cache_policy",
            value: "sieve",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;
    commit_parent_claim(
        &root,
        "parent-take-1",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x43,
            assertion_byte: 0x44,
            source_byte: 0x10,
            predicate: "cache_policy",
            value: "lru",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;
    let take_diff = parse_json(
        &run_mneme(&[
            "branch",
            "diff",
            "--workspace",
            root_str,
            "--branch",
            &take_id,
            "--json",
        ])?
        .stdout,
    )?;
    let take_cid = take_diff["conflicts"]
        .as_array()
        .ok_or_else(|| fail("take conflicts"))?
        .iter()
        .find(|item| item["kind"] == "competing-assertion")
        .and_then(|item| item["conflictId"].as_str())
        .ok_or_else(|| fail("take conflictId"))?
        .to_owned();
    let take_res = format!("{take_cid}=take-branch");
    let take_merge = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_str,
        "--branch",
        &take_id,
        "--resolution",
        &take_res,
        "--json",
    ])?;
    assert!(
        take_merge.status.success(),
        "take-branch merge failed: stdout={} stderr={}",
        String::from_utf8_lossy(&take_merge.stdout),
        String::from_utf8_lossy(&take_merge.stderr)
    );
    let ws = open_ws(&root)?;
    let parent_after = ws
        .current_record(rid(0x44))?
        .ok_or_else(|| fail("parent assertion 0x44"))?;
    assert_eq!(
        parent_after.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Retracted)
    );
    let branch_after = ws
        .current_record(rid(0x42))?
        .ok_or_else(|| fail("branch assertion 0x42"))?;
    assert_eq!(
        branch_after.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Proposed)
    );
    drop(ws);

    // 9. Create another branch, test clean rebase after non-conflicting parent commit, then abort it.
    let abort_created = parse_json(
        &run_mneme(&[
            "branch",
            "create",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--name",
            "exp-abort",
            "--json",
        ])?
        .stdout,
    )?;
    let abort_id = abort_created["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("abort_id"))?
        .to_owned();
    commit_parent_claim(
        &root,
        "parent-unrelated-1",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x51,
            assertion_byte: 0x52,
            source_byte: 0x10,
            predicate: "unrelated_flag",
            value: "enabled",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;
    let rebase_out = run_mneme(&[
        "branch",
        "rebase",
        "--workspace",
        root_str,
        "--branch",
        &abort_id,
        "--json",
    ])?;
    assert!(rebase_out.status.success());
    let rebased = parse_json(&rebase_out.stdout)?;
    assert_eq!(rebased["status"], "rebased");

    let abort_out = run_mneme(&[
        "branch",
        "abort",
        "--workspace",
        root_str,
        "--branch",
        &abort_id,
        "--reason",
        "superseded by other experiment",
        "--json",
    ])?;
    assert!(abort_out.status.success());
    let aborted = parse_json(&abort_out.stdout)?;
    assert_eq!(aborted["aborted"], true);
    assert_eq!(aborted["branchId"], abort_id);
    assert_eq!(aborted["reason"], "superseded by other experiment");

    // Aborted branch is gone.
    let inspect_missing = run_mneme(&[
        "branch",
        "inspect",
        "--workspace",
        root_str,
        "--branch",
        &abort_id,
        "--json",
    ])?;
    assert!(!inspect_missing.status.success());
    Ok(())
}

#[test]
fn cli_branch_enforces_live_erasure_barrier_on_diff_and_merge() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let root_str = root.to_str().ok_or_else(|| fail("utf8 root"))?;
    let subject = create_seeded_workspace(&root)?;
    let alpha = scope("alpha")?;

    // Commit a sensitive source on main that we will later forget.
    {
        let mut ws = open_ws(&root)?;
        let (secret_src, secret_blob) = mneme_memory::build_source(
            rid(0x60),
            rev(0x60),
            &alpha,
            mneme_memory::SourceOptions {
                bytes: b"CONFIDENTIAL_CANARY_TOKEN_998877",
                media_type: "text/plain",
                entity: Some(subject),
                path_hint: Some("secret.txt"),
            },
        )?;
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        engine.commit(mneme_memory::Batch {
            actor: "seed".to_owned(),
            scope: alpha.clone(),
            idempotency_key: "add-secret-src".to_owned(),
            records: vec![secret_src],
            source_blobs: vec![secret_blob],
            publications: Vec::new(),
        })?;
    }

    // Create branch anchored while secret_src is live, and commit evidence+assertion citing secret_src.
    let created = parse_json(
        &run_mneme(&[
            "branch",
            "create",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--name",
            "erasure-branch",
            "--json",
        ])?
        .stdout,
    )?;
    let branch_id = created["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("branch_id"))?
        .to_owned();
    commit_branch_claim(
        &root,
        &branch_id,
        "br-cites-secret",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x61,
            assertion_byte: 0x62,
            source_byte: 0x60,
            predicate: "secret_claim",
            value: "derived-from-secret",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    // Forget secret_src on main via CLI `mneme memory retain forget`.
    let forget_out = run_mneme(&[
        "memory",
        "retain",
        root_str,
        "forget",
        "--scope",
        ALPHA,
        "--actor",
        "privacy-operator",
        "--idempotency-key",
        "forget-secret-op",
        "--source",
        &rid(0x60).to_hex(),
    ])?;
    assert!(
        forget_out.status.success(),
        "forget failed: stdout={} stderr={}",
        String::from_utf8_lossy(&forget_out.stdout),
        String::from_utf8_lossy(&forget_out.stderr)
    );

    // Branch diff MUST report erasure violations and NEVER leak the forgotten canary text.
    let diff_out = run_mneme(&[
        "branch",
        "diff",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--json",
    ])?;
    assert!(diff_out.status.success());
    let diff_text = String::from_utf8_lossy(&diff_out.stdout);
    assert!(!diff_text.contains("CONFIDENTIAL_CANARY_TOKEN_998877"));
    let diff_json = parse_json(&diff_out.stdout)?;
    assert_eq!(diff_json["hasErasureViolations"], true);

    // Branch merge MUST refuse fail-closed with erasureBlocked == true!
    let merge_out = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--json",
    ])?;
    assert!(!merge_out.status.success());
    let merge_json = parse_json(&merge_out.stdout)?;
    assert_eq!(merge_json["merged"], false);
    assert_eq!(merge_json["erasureBlocked"], true);

    // Even attempting to pass a `--resolution` for an erasure conflict MUST refuse fail-closed!
    let erasure_cid = diff_json["conflicts"]
        .as_array()
        .ok_or_else(|| fail("conflicts"))?
        .iter()
        .find(|item| item["erasureViolation"] == true)
        .and_then(|item| item["conflictId"].as_str())
        .ok_or_else(|| fail("erasure conflictId"))?
        .to_owned();
    let bad_override = format!("{erasure_cid}=take-branch");
    let override_out = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_str,
        "--branch",
        &branch_id,
        "--resolution",
        &bad_override,
        "--json",
    ])?;
    assert!(!override_out.status.success());

    // Verify forgotten source was NEVER resurrected on main.
    let ws = open_ws(&root)?;
    assert!(ws.current_record(rid(0x62))?.is_none());
    Ok(())
}

struct RunningDaemon {
    child: std::process::Child,
    http: String,
    token: String,
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_daemon(
    session: &std::path::Path,
    socket: &std::path::Path,
    root_id: &str,
    revocations: &std::path::Path,
) -> TestResult<RunningDaemon> {
    let mut child = std::process::Command::new(mnemed_bin())
        .args([
            "serve",
            "--session",
            session.to_str().ok_or_else(|| fail("session utf8"))?,
            "--socket",
            socket.to_str().ok_or_else(|| fail("socket utf8"))?,
            "--http",
            "127.0.0.1:0",
            "--http-scope",
            ALPHA,
            "--http-scope",
            BETA,
            "--capability-root",
            root_id,
            "--capability-vault",
            VAULT,
            "--revocations",
            revocations
                .to_str()
                .ok_or_else(|| fail("revocations utf8"))?,
            "--require-capability",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| fail("daemon stdout missing"))?;
    let mut reader = std::io::BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let ready: serde_json::Value = serde_json::from_str(line.trim())?;
    assert_eq!(ready["ready"], true);
    let http = ready["http"]
        .as_str()
        .ok_or_else(|| fail("missing http addr"))?
        .to_owned();
    let token_file = ready["tokenFile"]
        .as_str()
        .ok_or_else(|| fail("missing tokenFile"))?;
    let token = std::fs::read_to_string(token_file)?.trim().to_owned();
    Ok(RunningDaemon { child, http, token })
}

fn http_post_mcp(
    addr: &str,
    bearer: &str,
    capability: &str,
    body: &serde_json::Value,
) -> TestResult<(u16, serde_json::Value)> {
    let payload = body.to_string();
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {bearer}\r\nX-Mneme-Capability: {capability}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let mut stream = std::net::TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(req.as_bytes())?;
    stream.flush()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw)?;
    let (head, body_text) = raw
        .split_once("\r\n\r\n")
        .ok_or_else(|| fail(format!("malformed http response: {raw}")))?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| fail("missing http status"))?
        .parse()?;
    let json: serde_json::Value = serde_json::from_str(body_text)?;
    Ok((status, json))
}

fn mcp_tool_call(id: u64, name: &str, arguments: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": arguments,
        }
    })
}

fn tool_text_json(rpc_response: &serde_json::Value) -> TestResult<serde_json::Value> {
    let text = rpc_response["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail(format!("missing tool text in {rpc_response}")))?;
    Ok(serde_json::from_str(text)?)
}

fn tagged_field<'a>(value: &'a mneme_core::Value, name: &str) -> TestResult<&'a mneme_core::Value> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .ok_or_else(|| fail(format!("missing tagged field {name:?}")))
}

#[test]
fn mnemed_branch_tools_enforce_scope_isolation_capabilities_and_wave6_recall() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let subject = create_seeded_workspace(&root)?;
    let alpha = scope("alpha")?;
    let beta = scope("beta")?;

    // Seed two dated accepted assertions in Scope A for Wave 6 temporal recall verification!
    {
        let mut ws = open_ws(&root)?;
        let jan_start = ts("2026-01-10T00:00:00Z")?;
        let jan_end = ts("2026-01-20T00:00:00Z")?;
        let jun_start = ts("2026-06-10T00:00:00Z")?;
        let jun_end = ts("2026-06-20T00:00:00Z")?;

        let mut records = Vec::new();
        records.extend(build_claim_drafts(&ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x71,
            assertion_byte: 0x72,
            source_byte: 0x10,
            predicate: "release_codename",
            value: "winter_solstice_kernel_v1",
            valid_time: mneme_core::ValidTime::between(jan_start, jan_end)?,
        }));
        records.extend(build_claim_drafts(&ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x73,
            assertion_byte: 0x74,
            source_byte: 0x10,
            predicate: "release_codename",
            value: "summer_solstice_kernel_v2",
            valid_time: mneme_core::ValidTime::between(jun_start, jun_end)?,
        }));
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        engine.commit(mneme_memory::Batch {
            actor: "seed-author".to_owned(),
            scope: alpha.clone(),
            idempotency_key: "seed-dated-claims".to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;

        // Accept both assertions so Current/Historical recall sees them cleanly.
        for (claim_byte, dec_byte, acc_rev_byte, key) in [
            (0x72_u8, 0x75_u8, 0x76_u8, "accept-jan"),
            (0x74_u8, 0x77_u8, 0x78_u8, "accept-jun"),
        ] {
            let base = ws.current_revision()?;
            let latest = ws
                .current_record(rid(claim_byte))?
                .ok_or_else(|| fail("missing seeded assertion"))?;
            let dec = mneme_memory::build_decision(
                rid(dec_byte),
                rev(dec_byte),
                &alpha,
                mneme_memory::DecisionOptions {
                    kind: mneme_memory::DecisionKind::Acceptance,
                    target: rid(claim_byte),
                    actor: "seed-author",
                    policy: "test-policy/v1",
                    input_revision: base,
                    outcome: "accepted",
                    rationale: "accept dated test claim",
                    evidence: &[],
                    related: &[],
                },
            );
            let accepted = mneme_memory::build_assertion_revision(
                &latest,
                rev(acc_rev_byte),
                mneme_core::Lifecycle::Accepted,
                mneme_core::Reference::local(rid(dec_byte), mneme_core::RecordKind::Decision),
                None,
            );
            let mut eng = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
            eng.commit(mneme_memory::Batch {
                actor: "seed-author".to_owned(),
                scope: alpha.clone(),
                idempotency_key: key.to_owned(),
                records: vec![dec, accepted],
                source_blobs: Vec::new(),
                publications: Vec::new(),
            })?;
        }
    }

    let session_path = temp.path().join("session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "mcp-branch-agent",
            "workspace_root": root,
            "scopes": [ALPHA, BETA]
        }))?,
    )?;

    let sock_dir = temp.path().join("run");
    std::fs::create_dir_all(&sock_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&sock_dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let socket = sock_dir.join("mnemed.sock");
    let rev_path = temp.path().join("revocations.json");
    mneme_sync::RevocationSet::new().save(&rev_path)?;

    let root_key = iroh::SecretKey::from_bytes(&[17_u8; 32]);
    let alpha_write_key = iroh::SecretKey::from_bytes(&[18_u8; 32]);
    let alpha_read_key = iroh::SecretKey::from_bytes(&[19_u8; 32]);
    let beta_write_key = iroh::SecretKey::from_bytes(&[20_u8; 32]);
    let now_secs =
        mneme_sync::timestamp_to_epoch_secs(mneme_store::Clock::now(&mneme_store::SystemClock))?;

    let alpha_write = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: alpha_write_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([alpha.clone()])?,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 1,
        },
    )?;
    let alpha_read = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: alpha_read_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([alpha.clone()])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;
    let beta_write = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: beta_write_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([beta])?,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;

    let b64_alpha_write = base64url_encode(&serde_json::to_vec(&alpha_write)?);
    let b64_alpha_read = base64url_encode(&serde_json::to_vec(&alpha_read)?);
    let b64_beta_write = base64url_encode(&serde_json::to_vec(&beta_write)?);

    let daemon = spawn_daemon(
        &session_path,
        &socket,
        &root_key.public().to_string(),
        &rev_path,
    )?;

    // 1. Verify tools/list registers all 5 branch tools + Wave 6 mneme_recall schema fields.
    let (status, listed) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )?;
    assert_eq!(status, 200);
    let tools = listed["result"]["tools"]
        .as_array()
        .ok_or_else(|| fail("tools array"))?;
    for expected in [
        "mneme_branch_create",
        "mneme_branch_list",
        "mneme_branch_diff",
        "mneme_branch_merge",
        "mneme_branch_abort",
        "mneme_recall",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == expected),
            "missing tool {expected}"
        );
    }
    let recall_schema = tools
        .iter()
        .find(|t| t["name"] == "mneme_recall")
        .ok_or_else(|| fail("recall schema"))?;
    assert!(recall_schema["inputSchema"]["properties"]["lexical_version"].is_object());
    assert!(recall_schema["inputSchema"]["properties"]["language_hint"].is_object());
    assert!(recall_schema["inputSchema"]["properties"]["temporal_constraint"].is_object());

    // 2. ReadOnly token CANNOT create a branch in Scope A.
    let (status, denied_create) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            2,
            "mneme_branch_create",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "ro-create",
                "scope": ALPHA,
                "name": "ro-should-fail"
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(denied_create["result"]["isError"], true);

    // 3. Write token creates a branch in Scope A.
    let (status, create_resp) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            3,
            "mneme_branch_create",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-create",
                "scope": ALPHA,
                "name": "alpha-feature",
                "purpose": "test mcp branch lifecycle"
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(create_resp["result"]["isError"], false, "{create_resp}");
    let created = tool_text_json(&create_resp)?;
    let branch_id = created["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("branchId"))?
        .to_owned();

    // Commit a speculative claim on alpha-feature.
    commit_branch_claim(
        &root,
        &branch_id,
        "mcp-br-claim",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x81,
            assertion_byte: 0x82,
            source_byte: 0x10,
            predicate: "mcp_flag",
            value: "branch-val",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    // 4. ReadOnly token on Scope A can list & diff Scope A's branch.
    let (_, list_resp) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            4,
            "mneme_branch_list",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "ar-list",
                "scope": ALPHA
            }),
        ),
    )?;
    assert_eq!(list_resp["result"]["isError"], false);
    let listed_a = tool_text_json(&list_resp)?;
    assert_eq!(listed_a["totalCount"], 1);
    assert_eq!(listed_a["branches"][0]["branchId"], branch_id);

    let (_, diff_resp) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            5,
            "mneme_branch_diff",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "ar-diff",
                "scope": ALPHA,
                "branch": branch_id
            }),
        ),
    )?;
    assert_eq!(diff_resp["result"]["isError"], false);
    let diff_a = tool_text_json(&diff_resp)?;
    assert_eq!(diff_a["addedCount"], 2);

    // 5. STRICT SCOPE ISOLATION: Scope B token CANNOT list, diff, merge, or abort Scope A's branch!
    let (_, beta_list) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_beta_write,
        &mcp_tool_call(
            6,
            "mneme_branch_list",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "bw-list",
                "scope": BETA
            }),
        ),
    )?;
    assert_eq!(beta_list["result"]["isError"], false);
    assert_eq!(tool_text_json(&beta_list)?["totalCount"], 0);

    // Scope B token requesting Scope A directly -> denied!
    let (_, beta_cross_scope) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_beta_write,
        &mcp_tool_call(
            7,
            "mneme_branch_diff",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "bw-diff-alpha",
                "scope": ALPHA,
                "branch": branch_id
            }),
        ),
    )?;
    assert_eq!(beta_cross_scope["result"]["isError"], true);

    // Scope B token requesting Scope B while naming Scope A's branch ID -> refused!
    for (rpc_id, tool_name) in [
        (8_u64, "mneme_branch_diff"),
        (9_u64, "mneme_branch_merge"),
        (10_u64, "mneme_branch_abort"),
    ] {
        let (_, cross_branch) = http_post_mcp(
            &daemon.http,
            &daemon.token,
            &b64_beta_write,
            &mcp_tool_call(
                rpc_id,
                tool_name,
                serde_json::json!({
                    "contract_version": 1,
                    "request_id": format!("bw-cross-{rpc_id}"),
                    "scope": BETA,
                    "branch": branch_id
                }),
            ),
        )?;
        assert_eq!(
            cross_branch["result"]["isError"], true,
            "Scope B must not access Scope A branch via {tool_name}: {cross_branch}"
        );
    }

    // 6. Conflicting parent commit -> MCP merge fails closed -> explicit resolutions merge succeeds!
    commit_parent_claim(
        &root,
        "mcp-parent-conflict",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0x83,
            assertion_byte: 0x84,
            source_byte: 0x10,
            predicate: "mcp_flag",
            value: "parent-val",
            valid_time: mneme_core::ValidTime::always(),
        },
    )?;

    let (_, merge_refused) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            11,
            "mneme_branch_merge",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-merge-fail",
                "scope": ALPHA,
                "branch": branch_id
            }),
        ),
    )?;
    assert_eq!(merge_refused["result"]["isError"], true);
    let refused_body = tool_text_json(&merge_refused)?;
    assert_eq!(refused_body["merged"], false);
    let conflict_id = refused_body["report"]["conflicts"]
        .as_array()
        .ok_or_else(|| fail("conflicts array"))?
        .iter()
        .find(|item| item["kind"] == "competing-assertion")
        .and_then(|item| item["conflictId"].as_str())
        .ok_or_else(|| fail("missing conflictId"))?
        .to_owned();

    let (_, merge_ok) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            12,
            "mneme_branch_merge",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-merge-ok",
                "scope": ALPHA,
                "branch": branch_id,
                "resolutions": {
                    conflict_id: "mark-disputed"
                }
            }),
        ),
    )?;
    assert_eq!(merge_ok["result"]["isError"], false, "{merge_ok}");
    let merged_body = tool_text_json(&merge_ok)?;
    assert_eq!(merged_body["merged"], true);
    assert_eq!(merged_body["policy"], "mark-disputed");

    // 7. Create a second branch in Scope A and abort it via `mneme_branch_abort`.
    let (_, create_2) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            13,
            "mneme_branch_create",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-create-2",
                "scope": ALPHA,
                "name": "alpha-throwaway"
            }),
        ),
    )?;
    assert_eq!(create_2["result"]["isError"], false);
    let (_, abort_2) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            14,
            "mneme_branch_abort",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-abort-2",
                "scope": ALPHA,
                "branch": "alpha-throwaway",
                "reason": "no longer needed"
            }),
        ),
    )?;
    assert_eq!(abort_2["result"]["isError"], false, "{abort_2}");
    assert_eq!(tool_text_json(&abort_2)?["aborted"], true);

    // 8. Wave 6 `mneme_recall` over live `mnemed` with `temporal_constraint` + `lexical_version: "bm25f-v3"`.
    let (status, recall_v3) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            15,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "w6-recall-jan",
                "scope": ALPHA,
                "query": "solstice kernel",
                "at": "2026-07-01T00:00:00Z",
                "temporal": "historical",
                "lexical_version": "bm25f-v3",
                "language_hint": "en",
                "temporal_constraint": {
                    "valid_between": ["2026-01-01T00:00:00Z", "2026-01-31T23:59:59Z"]
                }
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(recall_v3["result"]["isError"], false, "{recall_v3}");
    let recall_text = recall_v3["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("recall text"))?;
    let decoded = mneme_core::decode_document(recall_text)?;
    let data = tagged_field(&decoded, "data")?;
    let ctx = tagged_field(data, "context")?;
    let index_versions = tagged_field(ctx, "index-versions")?;
    assert_eq!(
        tagged_field(index_versions, "lexical")?.as_string(),
        Some("mneme-lexical-bm25f-v3")
    );
    assert_eq!(
        tagged_field(index_versions, "temporal-index")?.as_string(),
        Some("mneme-bitemporal-interval-v1")
    );
    assert_eq!(
        tagged_field(data, "lexical-version")?.as_string(),
        Some("bm25f-v3")
    );
    assert_eq!(tagged_field(data, "language-hint")?.as_string(), Some("en"));
    let temporal_plan = tagged_field(data, "temporal-plan")?;
    assert_eq!(
        tagged_field(temporal_plan, "is-hard-filter")?,
        &mneme_core::Value::Boolean(true)
    );
    let query_budget = tagged_field(data, "query-budget")?;
    assert_eq!(
        tagged_field(query_budget, "strategy")?.as_string(),
        Some("pass-through")
    );
    let candidates = tagged_field(data, "candidates")?
        .as_sequence()
        .ok_or_else(|| fail("candidates seq"))?;
    assert!(!candidates.is_empty());
    let joined_texts: String = candidates
        .iter()
        .filter_map(|item| {
            item.as_dictionary()
                .and_then(|d| d.get(&mneme_core::Value::symbol("text")))
                .and_then(mneme_core::Value::as_string)
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        joined_texts.contains("winter_solstice_kernel_v1"),
        "expected January hit, got: {joined_texts}"
    );
    assert!(
        !joined_texts.contains("summer_solstice_kernel_v2"),
        "June claim must be filtered out by January valid_between: {joined_texts}"
    );

    // 9. Verify `lexical_version: "bm25-v2"` is selectable and transparently reported.
    let (status, recall_v2) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            16,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "w6-recall-v2",
                "scope": ALPHA,
                "query": "solstice kernel",
                "at": "2026-07-01T00:00:00Z",
                "temporal": "historical",
                "lexical_version": "bm25-v2"
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(recall_v2["result"]["isError"], false, "{recall_v2}");
    let v2_text = recall_v2["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("v2 text"))?;
    let v2_doc = mneme_core::decode_document(v2_text)?;
    let v2_data = tagged_field(&v2_doc, "data")?;
    assert_eq!(
        tagged_field(v2_data, "lexical-version")?.as_string(),
        Some("bm25-v2")
    );
    let v2_versions = tagged_field(tagged_field(v2_data, "context")?, "index-versions")?;
    assert_eq!(
        tagged_field(v2_versions, "lexical")?.as_string(),
        Some("mneme-lexical-bm25-v2")
    );

    // 10. Also verify CLI `mneme memory recall` with `--valid-between` and `--lexical-version bm25f-v3`.
    let root_str = root.to_str().ok_or_else(|| fail("utf8 root"))?;
    let cli_recall = run_mneme(&[
        "memory",
        "recall",
        root_str,
        "--scope",
        ALPHA,
        "--query",
        "solstice kernel",
        "--at",
        "2026-07-01T00:00:00Z",
        "--temporal",
        "historical",
        "--lexical-version",
        "bm25f-v3",
        "--valid-between",
        "2026-06-01T00:00:00Z..2026-06-30T23:59:59Z",
        "--json",
    ])?;
    assert!(
        cli_recall.status.success(),
        "cli recall stderr: {}",
        String::from_utf8_lossy(&cli_recall.stderr)
    );
    let cli_recall_json = parse_json(&cli_recall.stdout)?;
    assert_eq!(cli_recall_json["lexicalVersion"], "bm25f-v3");
    assert_eq!(cli_recall_json["temporalPlan"]["isHardFilter"], true);
    let cli_texts: String = cli_recall_json["candidates"]
        .as_array()
        .ok_or_else(|| fail("candidates"))?
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(cli_texts.contains("summer_solstice_kernel_v2"));
    assert!(!cli_texts.contains("winter_solstice_kernel_v1"));

    Ok(())
}

#[test]
fn cli_entity_resolve_inspects_egraph_equivalence_classes() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let root_str = root.to_str().ok_or_else(|| fail("utf8 root"))?;
    let entity_a = create_seeded_workspace(&root)?;
    let alpha = scope("alpha")?;

    // Commit a second entity + accepted `same_entity` relation bridging them.
    let entity_b = rid(0x91);
    {
        let mut ws = open_ws(&root)?;
        let ent_b = mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: entity_b,
            revision_id: rev(0x91),
            predecessor: None,
            scope: alpha.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("project"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string("Alpha Alias"),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        };
        let same_rel = mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Relation,
            record_id: rid(0x92),
            revision_id: rev(0x92),
            predecessor: None,
            scope: alpha.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("relation-type"),
                    mneme_core::Value::symbol(mneme_datalog::SAME_ENTITY_PREDICATE),
                ),
                (
                    mneme_core::Symbol::from("from"),
                    mneme_core::Reference::local(entity_a, mneme_core::RecordKind::Entity)
                        .to_value(),
                ),
                (
                    mneme_core::Symbol::from("to"),
                    mneme_core::Reference::local(entity_b, mneme_core::RecordKind::Entity)
                        .to_value(),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        };
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        engine.commit(mneme_memory::Batch {
            actor: "seed-author".to_owned(),
            scope: alpha,
            idempotency_key: "seed-same-entity".to_owned(),
            records: vec![ent_b, same_rel],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
    }

    let out = run_mneme(&[
        "entity",
        "resolve",
        root_str,
        &entity_b.to_hex(),
        "--scope",
        ALPHA,
        "--stratum",
        "proposed",
        "--neighborhood",
        "--json",
    ])?;
    assert!(
        out.status.success(),
        "entity resolve stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let resolved = parse_json(&out.stdout)?;
    let members = resolved["resolution"]["members"]
        .as_array()
        .ok_or_else(|| fail("members array"))?;
    assert!(members.iter().any(|id| id == &entity_a.to_hex()));
    assert!(members.iter().any(|id| id == &entity_b.to_hex()));
    Ok(())
}

#[test]
fn agent_stdio_mcp_supports_branch_tools_scope_isolation_and_wave6_recall() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let subject = create_seeded_workspace(&root)?;
    let alpha = scope("alpha")?;

    commit_parent_claim(
        &root,
        "stdio-jan",
        &ClaimDraftInput {
            scope: &alpha,
            subject,
            evidence_byte: 0xa1,
            assertion_byte: 0xa2,
            source_byte: 0x10,
            predicate: "stdio_metric",
            value: "stdio_january_signal_alpha",
            valid_time: mneme_core::ValidTime::between(
                ts("2026-01-05T00:00:00Z")?,
                ts("2026-01-25T00:00:00Z")?,
            )?,
        },
    )?;

    let session_path = temp.path().join("stdio-session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "stdio-branch-agent",
            "workspace_root": root,
            "scopes": [ALPHA]
        }))?,
    )?;

    let reqs = [
        mcp_tool_call(
            1,
            "mneme_branch_create",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-br-create",
                "scope": ALPHA,
                "name": "stdio-branch"
            }),
        ),
        mcp_tool_call(
            2,
            "mneme_branch_list",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-br-list",
                "scope": ALPHA
            }),
        ),
        mcp_tool_call(
            3,
            "mneme_branch_list",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-br-denied",
                "scope": BETA
            }),
        ),
        mcp_tool_call(
            4,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-w6-recall",
                "scope": ALPHA,
                "query": "stdio_january_signal_alpha",
                "at": "2026-02-01T00:00:00Z",
                "temporal": "inspection",
                "lexical_version": "bm25f-v3",
                "language_hint": "en",
                "temporal_constraint": {
                    "valid_at": "2026-01-15T00:00:00Z"
                }
            }),
        ),
        mcp_tool_call(
            5,
            "mneme_branch_abort",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-br-abort",
                "scope": ALPHA,
                "branch": "stdio-branch",
                "reason": "cleanup"
            }),
        ),
    ];

    let mut child = std::process::Command::new(mneme_bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session_path.to_str().ok_or_else(|| fail("session utf8"))?,
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().ok_or_else(|| fail("stdin"))?;
        for req in &reqs {
            writeln!(stdin, "{req}")?;
        }
    }
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "stdio mcp stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<serde_json::Value> = String::from_utf8(output.stdout)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(lines.len(), reqs.len());

    // 1. Create succeeded.
    assert_eq!(lines[0]["result"]["isError"], false);
    assert_eq!(tool_text_json(&lines[0])?["branch"]["name"], "stdio-branch");

    // 2. List on authorized ALPHA succeeded.
    assert_eq!(lines[1]["result"]["isError"], false);
    assert_eq!(tool_text_json(&lines[1])?["totalCount"], 1);

    // 3. List on unauthorized BETA denied.
    assert_eq!(lines[2]["result"]["isError"], true);

    // 4. Wave 6 recall with valid_at + bm25f-v3 returned exact hit with diagnostics.
    assert_eq!(lines[3]["result"]["isError"], false, "{}", lines[3]);
    let recall_text = lines[3]["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("recall text"))?;
    let decoded = mneme_core::decode_document(recall_text)?;
    let data = tagged_field(&decoded, "data")?;
    assert_eq!(
        tagged_field(data, "lexical-version")?.as_string(),
        Some("bm25f-v3")
    );
    let candidates = tagged_field(data, "candidates")?
        .as_sequence()
        .ok_or_else(|| fail("candidates"))?;
    assert!(!candidates.is_empty());

    // 5. Abort succeeded.
    assert_eq!(lines[4]["result"]["isError"], false);
    assert_eq!(tool_text_json(&lines[4])?["aborted"], true);

    Ok(())
}

#[test]
fn audit_regressions_atomic_mixed_merge_non_semantic_rejection_and_cli_budget_validation()
-> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws");
    let root_s = root.to_str().ok_or_else(|| fail("ws utf8"))?;
    let entity_id = create_seeded_workspace(&root)?;
    let alpha = scope("alpha")?;

    // Create a branch for mixed ConcurrentRecordEdit + CompetingAssertion resolution.
    let create_out = run_mneme(&[
        "branch",
        "create",
        "--workspace",
        root_s,
        "--scope",
        ALPHA,
        "--name",
        "mixed-atomic",
        "--json",
    ])?;
    assert!(create_out.status.success());
    let branch_hex = parse_json(&create_out.stdout)?["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("branchId"))?
        .to_owned();
    let branch_id =
        mneme_store::BranchId::from_hex(&branch_hex).ok_or_else(|| fail("branch_id"))?;

    // Edit the same entity record concurrently on parent AND branch, plus add
    // distinct-ID competing assertions on `(entity_id, "cache-mode")`.
    let base_entity = open_ws(&root)?
        .snapshot()?
        .records
        .into_iter()
        .find(|record| record.record_id == entity_id)
        .ok_or_else(|| fail("seed entity missing"))?;

    // Parent update to entity + parent assertion.
    let mut parent_entity_payload = base_entity.payload.clone();
    parent_entity_payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("Alpha Parent Label"),
    );
    let parent_entity_draft = mneme_store::RecordDraft {
        schema_version: base_entity.schema_version,
        kind: base_entity.kind,
        record_id: base_entity.record_id,
        revision_id: rev(0x81),
        predecessor: Some(base_entity.revision_id),
        scope: alpha.clone(),
        payload: parent_entity_payload,
    };
    let mut parent_drafts = vec![parent_entity_draft];
    parent_drafts.extend(build_claim_drafts(&ClaimDraftInput {
        scope: &alpha,
        subject: entity_id,
        evidence_byte: 0x82,
        assertion_byte: 0x83,
        source_byte: 0x10,
        predicate: "cache-mode",
        value: "write-through",
        valid_time: mneme_core::ValidTime::Unknown,
    }));
    {
        let mut ws = open_ws(&root)?;
        let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        engine.commit(mneme_memory::Batch {
            actor: "parent-author".to_owned(),
            scope: alpha.clone(),
            idempotency_key: "parent-mixed-commit".to_owned(),
            records: parent_drafts,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
    }

    // Branch update to same entity + competing branch assertion.
    let mut branch_entity_payload = base_entity.payload.clone();
    branch_entity_payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("Alpha Branch Label"),
    );
    let branch_entity_draft = mneme_store::RecordDraft {
        schema_version: base_entity.schema_version,
        kind: base_entity.kind,
        record_id: base_entity.record_id,
        revision_id: rev(0x84),
        predecessor: Some(base_entity.revision_id),
        scope: alpha.clone(),
        payload: branch_entity_payload,
    };
    let mut branch_drafts = vec![branch_entity_draft];
    branch_drafts.extend(build_claim_drafts(&ClaimDraftInput {
        scope: &alpha,
        subject: entity_id,
        evidence_byte: 0x85,
        assertion_byte: 0x86,
        source_byte: 0x10,
        predicate: "cache-mode",
        value: "write-back",
        valid_time: mneme_core::ValidTime::Unknown,
    }));
    open_ws(&root)?.commit_on_branch(
        branch_id,
        mneme_store::BranchCommitCommand {
            actor: "branch-author".to_owned(),
            idempotency_key: "branch-mixed-commit".to_owned(),
            records: branch_drafts,
            source_blobs: Vec::new(),
        },
    )?;

    let parent_head_before = open_ws(&root)?.current_revision()?;

    // m1: Reject non-semantic conflict resolution (`stale-base`) without mutating parent!
    let bad_stale = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_s,
        "--branch",
        &branch_hex,
        "--resolution",
        "stale-base=take-branch",
        "--json",
    ])?;
    assert!(!bad_stale.status.success());
    assert_eq!(open_ws(&root)?.current_revision()?, parent_head_before);

    // Fetch exact conflict IDs via `mneme branch diff --json`.
    let diff_out = run_mneme(&[
        "branch",
        "diff",
        "--workspace",
        root_s,
        "--branch",
        &branch_hex,
        "--json",
    ])?;
    assert!(diff_out.status.success());
    let diff_json = parse_json(&diff_out.stdout)?;
    let conflicts = diff_json["conflicts"]
        .as_array()
        .ok_or_else(|| fail("conflicts array"))?;
    let concurrent_id = conflicts
        .iter()
        .find(|item| item["kind"] == "concurrent-record-edit")
        .and_then(|item| item["conflictId"].as_str())
        .ok_or_else(|| fail("missing concurrent-record-edit conflict"))?
        .to_owned();
    let competing_id = conflicts
        .iter()
        .find(|item| item["kind"] == "competing-assertion")
        .and_then(|item| item["conflictId"].as_str())
        .ok_or_else(|| fail("missing competing-assertion conflict"))?
        .to_owned();

    // B1/B2/B3: Atomic mixed merge (`take-branch` on same-ID edit + `mark-disputed` on competing assertion).
    let res_concurrent = format!("{concurrent_id}=take-branch");
    let res_competing = format!("{competing_id}=mark-disputed");
    let merge_out = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_s,
        "--branch",
        &branch_hex,
        "--idempotency-key",
        "mixed-atomic-merge-1",
        "--resolution",
        &res_concurrent,
        "--resolution",
        &res_competing,
        "--json",
    ])?;
    assert!(
        merge_out.status.success(),
        "mixed atomic merge failed: stdout={} stderr={}",
        String::from_utf8_lossy(&merge_out.stdout),
        String::from_utf8_lossy(&merge_out.stderr)
    );
    let merged_json = parse_json(&merge_out.stdout)?;
    assert_eq!(merged_json["merged"], true);
    assert_eq!(merged_json["policy"], "mark-disputed");
    assert_eq!(
        merged_json["disputedPairs"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1
    );

    // Verify parent state: entity carries branch's edit, both assertions are Disputed, branch is Merged.
    let ws = open_ws(&root)?;
    let snap = ws.snapshot()?;
    let merged_entity = snap
        .records
        .iter()
        .find(|record| record.record_id == entity_id)
        .ok_or_else(|| fail("entity missing"))?;
    assert_eq!(
        merged_entity
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string),
        Some("Alpha Branch Label")
    );
    let parent_claim = snap
        .records
        .iter()
        .find(|record| record.record_id == rid(0x83))
        .ok_or_else(|| fail("parent claim missing"))?;
    let branch_claim = snap
        .records
        .iter()
        .find(|record| record.record_id == rid(0x86))
        .ok_or_else(|| fail("branch claim missing"))?;
    assert_eq!(
        parent_claim.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Disputed)
    );
    assert_eq!(
        branch_claim.assertion_lifecycle(),
        Some(mneme_core::Lifecycle::Disputed)
    );
    let meta = ws
        .branch(branch_id)?
        .ok_or_else(|| fail("merged branch history should persist"))?;
    assert_eq!(meta.state, mneme_store::BranchState::Merged);

    // B2 idempotent retry with identical `--idempotency-key` returns the same commit revision & sequence.
    let replay_out = run_mneme(&[
        "branch",
        "merge",
        "--workspace",
        root_s,
        "--branch",
        &branch_hex,
        "--idempotency-key",
        "mixed-atomic-merge-1",
        "--resolution",
        &res_concurrent,
        "--resolution",
        &res_competing,
        "--json",
    ])?;
    assert!(
        replay_out.status.success(),
        "idempotent replay failed: stdout={} stderr={}",
        String::from_utf8_lossy(&replay_out.stdout),
        String::from_utf8_lossy(&replay_out.stderr)
    );
    let replay_json = parse_json(&replay_out.stdout)?;
    assert_eq!(replay_json["revision"], merged_json["revision"]);
    assert_eq!(replay_json["sequence"], merged_json["sequence"]);

    // m2: CLI `--query-budget-bytes` rejects 0 and > HARD_MAX_QUERY_BYTES instead of silent clamping.
    let zero_budget = run_mneme(&[
        "memory",
        "recall",
        "--root",
        root_s,
        "--scope",
        ALPHA,
        "--query",
        "alpha",
        "--query-budget-bytes",
        "0",
    ])?;
    assert!(!zero_budget.status.success());
    let over_budget = run_mneme(&[
        "memory",
        "recall",
        "--root",
        root_s,
        "--scope",
        ALPHA,
        "--query",
        "alpha",
        "--query-budget-bytes",
        "262145",
    ])?;
    assert!(!over_budget.status.success());

    Ok(())
}

#[test]
fn audit_regressions_per_scope_same_branch_name_and_mcp_caps() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("ws");
    let root_s = root.to_str().ok_or_else(|| fail("ws utf8"))?;
    let _entity = create_seeded_workspace(&root)?;

    // M1: Two distinct scopes can independently create and manage a branch with
    // the exact same name ("shared-draft") via CLI `--scope` and stdio MCP
    // without collision or cross-scope existence oracle.
    let create_a = run_mneme(&[
        "branch",
        "create",
        "--workspace",
        root_s,
        "--scope",
        ALPHA,
        "--name",
        "shared-draft",
        "--json",
    ])?;
    assert!(create_a.status.success());
    let branch_a_id = parse_json(&create_a.stdout)?["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("branch_a_id"))?
        .to_owned();

    let create_b = run_mneme(&[
        "branch",
        "create",
        "--workspace",
        root_s,
        "--scope",
        BETA,
        "--name",
        "shared-draft",
        "--json",
    ])?;
    assert!(
        create_b.status.success(),
        "same branch name in different scope must succeed: stderr={}",
        String::from_utf8_lossy(&create_b.stderr)
    );
    let branch_b_id = parse_json(&create_b.stdout)?["branch"]["branchId"]
        .as_str()
        .ok_or_else(|| fail("branch_b_id"))?
        .to_owned();
    assert_ne!(branch_a_id, branch_b_id);

    // Inspect by name with `--scope` disambiguates cleanly.
    let inspect_a = run_mneme(&[
        "branch",
        "inspect",
        "--workspace",
        root_s,
        "--scope",
        ALPHA,
        "--branch",
        "shared-draft",
        "--json",
    ])?;
    assert!(inspect_a.status.success());
    assert_eq!(
        parse_json(&inspect_a.stdout)?["branch"]["branchId"],
        branch_a_id
    );

    let inspect_b = run_mneme(&[
        "branch",
        "inspect",
        "--workspace",
        root_s,
        "--scope",
        BETA,
        "--branch",
        "shared-draft",
        "--json",
    ])?;
    assert!(inspect_b.status.success());
    assert_eq!(
        parse_json(&inspect_b.stdout)?["branch"]["branchId"],
        branch_b_id
    );

    // Open an ALPHA-only stdio MCP session and verify:
    //  1) M1: `mneme_branch_diff` on `"shared-draft"` resolves ALPHA's branch unambiguously.
    //  2) M2: Wave 6 `mneme_recall` rejects over-cap `max_items` with Limit error.
    //  3) m4: `mneme_branch_merge` rejects an oversized (> 256 B) conflict ID key in `resolutions`.
    let session_path = dir.path().join("alpha-session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "alpha-agent",
            "workspace_root": root,
            "scopes": [ALPHA]
        }))?,
    )?;

    let oversized_conflict_id = "c".repeat(300);
    let mut oversized_resolutions = serde_json::Map::new();
    oversized_resolutions.insert(
        oversized_conflict_id,
        serde_json::Value::String("take-branch".to_owned()),
    );
    let reqs = vec![
        mcp_tool_call(
            1,
            "mneme_branch_diff",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "m1-diff-shared",
                "scope": ALPHA,
                "branch": "shared-draft"
            }),
        ),
        mcp_tool_call(
            2,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "m2-over-items",
                "scope": ALPHA,
                "query": "alpha",
                "at": "2026-02-01T00:00:00Z",
                "lexical_version": "bm25f-v3",
                "max_items": "999999"
            }),
        ),
        mcp_tool_call(
            3,
            "mneme_branch_merge",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "m4-over-key",
                "scope": ALPHA,
                "branch": "shared-draft",
                "resolutions": serde_json::Value::Object(oversized_resolutions)
            }),
        ),
        mcp_tool_call(
            4,
            "mneme_branch_abort",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "m1-abort-shared-a",
                "scope": ALPHA,
                "branch": "shared-draft"
            }),
        ),
    ];

    let mut child = std::process::Command::new(mneme_bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session_path.to_str().ok_or_else(|| fail("session utf8"))?,
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().ok_or_else(|| fail("stdin"))?;
        for req in &reqs {
            writeln!(stdin, "{req}")?;
        }
    }
    let output = child.wait_with_output()?;
    assert!(output.status.success());
    let lines: Vec<serde_json::Value> = String::from_utf8(output.stdout)?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(lines.len(), reqs.len());

    // 1. ALPHA diff resolved ALPHA's "shared-draft" cleanly.
    assert_eq!(lines[0]["result"]["isError"], false, "{}", lines[0]);
    assert_eq!(
        tool_text_json(&lines[0])?["branch"]["branchId"],
        branch_a_id
    );

    // 2. Over-cap max_items rejected fail-closed.
    assert_eq!(lines[1]["result"]["isError"], true, "{}", lines[1]);

    // 3. Oversized resolution key rejected fail-closed.
    assert_eq!(lines[2]["result"]["isError"], true, "{}", lines[2]);

    // 4. Aborting ALPHA's "shared-draft" leaves BETA's "shared-draft" intact!
    assert_eq!(lines[3]["result"]["isError"], false, "{}", lines[3]);
    let inspect_b_after = run_mneme(&[
        "branch",
        "inspect",
        "--workspace",
        root_s,
        "--scope",
        BETA,
        "--branch",
        "shared-draft",
        "--json",
    ])?;
    assert!(inspect_b_after.status.success());
    assert_eq!(
        parse_json(&inspect_b_after.stdout)?["branch"]["branchId"],
        branch_b_id
    );

    Ok(())
}
