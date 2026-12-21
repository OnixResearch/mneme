//! End-to-end tests for Wave 8 CLI & MCP wiring of Wave 7 `mneme-core#68`:
//! Procedural Playbooks (`mneme playbook`, `mneme_playbook_*`) and Prospective
//! Memory DBSP Watches (`mneme watch poll`, `mneme_watch_poll`) across `mneme`
//! CLI, `mneme agent mcp`, and live `mnemed`.

use std::io::{BufRead as _, Read as _, Write as _};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const ALPHA: &str = "project:alpha";
const BETA: &str = "project:beta";
const VAULT: &str = "playbook-watch-test-vault";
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

fn parse_json(bytes: &[u8]) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_slice(bytes)?)
}

fn scope(local: &str) -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        local,
    )?)
}

fn rid(tag: u8, index: u32) -> mneme_core::RecordId {
    let mut bytes = [0_u8; 16];
    bytes[0] = tag;
    bytes[12..16].copy_from_slice(&index.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
}

fn rev(tag: u8, index: u32) -> mneme_core::RevisionId {
    let mut bytes = [0_u8; 16];
    bytes[0] = tag;
    bytes[12..16].copy_from_slice(&index.to_be_bytes());
    mneme_core::RevisionId::from_bytes(bytes)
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

fn entity_draft(
    scope_id: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    predecessor: Option<mneme_core::RevisionId>,
    entity_type: &str,
    label: &str,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor,
        scope: scope_id.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(entity_type),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label.to_owned()),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn commit_records(
    root: &std::path::Path,
    scope_id: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
) -> TestResult<mneme_core::WorkspaceRevisionId> {
    let mut ws = open_ws(root)?;
    let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
    let receipt = engine.commit(mneme_memory::Batch {
        actor: "test-seeder".to_owned(),
        scope: scope_id.clone(),
        idempotency_key: key.to_owned(),
        records,
        source_blobs,
        publications: Vec::new(),
    })?;
    Ok(receipt.revision)
}

fn commit_accepted_assertion(
    root: &std::path::Path,
    scope_id: &mneme_core::ScopeId,
    subject: mneme_core::RecordId,
    predicate: &str,
    value: &str,
    index: u32,
) -> TestResult<mneme_core::WorkspaceRevisionId> {
    let src_id = rid(0x70, index);
    let src_rev = rev(0x71, index);
    let ev_id = rid(0x72, index);
    let ev_rev = rev(0x73, index);
    let asrt_id = rid(0x74, index);
    let asrt_rev = rev(0x75, index);
    let dec_id = rid(0x76, index);
    let dec_rev = rev(0x77, index);

    let text = format!("{predicate}={value}");
    let path_hint = format!("claim-{index}.txt");
    let (src_draft, blob) = mneme_memory::build_source(
        src_id,
        src_rev,
        scope_id,
        mneme_memory::SourceOptions {
            bytes: text.as_bytes(),
            media_type: "text/plain",
            entity: Some(subject),
            path_hint: Some(&path_hint),
        },
    )?;
    let evidence = mneme_memory::build_evidence(
        ev_id,
        ev_rev,
        scope_id,
        mneme_memory::EvidenceOptions {
            assertion: asrt_id,
            source: src_id,
            source_revision: src_rev,
            span: None,
            anchor: Some(predicate),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let proposed = mneme_memory::build_proposed_assertion(
        asrt_id,
        asrt_rev,
        scope_id,
        mneme_memory::ProposedAssertionOptions {
            subject,
            predicate,
            value: mneme_core::Value::string(value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_memory::Origin::AuthoredStatement,
            asserted_by: "watch-tester",
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                ev_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    commit_records(
        root,
        scope_id,
        &format!("propose-{index}"),
        vec![src_draft, evidence, proposed],
        vec![blob],
    )?;

    let mut ws = open_ws(root)?;
    let current = ws
        .current_record(asrt_id)?
        .ok_or_else(|| fail("proposed assertion missing"))?;
    let base_rev = ws.current_revision()?;
    let decision = mneme_memory::build_decision(
        dec_id,
        dec_rev,
        scope_id,
        mneme_memory::DecisionOptions {
            kind: mneme_memory::DecisionKind::Acceptance,
            target: asrt_id,
            actor: "watch-tester",
            policy: "watch-policy/v1",
            input_revision: base_rev,
            outcome: "accepted",
            rationale: "verified observation",
            evidence: &[],
            related: &[],
        },
    );
    let accepted = mneme_memory::build_assertion_revision(
        &current,
        rev(0x78, index),
        mneme_core::Lifecycle::Accepted,
        mneme_core::Reference::local(dec_id, mneme_core::RecordKind::Decision),
        None,
    );
    let mut engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
    let receipt = engine.commit(mneme_memory::Batch {
        actor: "watch-tester".to_owned(),
        scope: scope_id.clone(),
        idempotency_key: format!("accept-{index}"),
        records: vec![decision, accepted],
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })?;
    Ok(receipt.revision)
}

fn forget_record(
    root: &std::path::Path,
    scope_id: &mneme_core::ScopeId,
    target: mneme_core::RecordId,
    target_kind: &str,
    key: &str,
) -> TestResult<mneme_core::WorkspaceRevisionId> {
    let mut ws = open_ws(root)?;
    let base = ws.current_revision()?;
    let generation = ws.eligibility_generation()?.saturating_add(1);
    let receipt = ws.commit(mneme_store::CommitCommand {
        base,
        actor: "retention-tester".to_owned(),
        scope: scope_id.clone(),
        idempotency_key: key.to_owned(),
        records: Vec::new(),
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: Some(mneme_store::RetentionCommit {
            operation_id: key.to_owned(),
            operation_kind: "forget".to_owned(),
            policy_version: "1".to_owned(),
            selectors: Vec::new(),
            suppressions: vec![mneme_store::RetentionSuppression {
                operation_id: key.to_owned(),
                target,
                revision: None,
                target_kind: target_kind.to_owned(),
                mode: mneme_store::SuppressionMode::Forgotten,
                content_digest: None,
                generation,
            }],
            locations: Vec::new(),
            retained_metadata: Vec::new(),
        }),
    })?;
    Ok(receipt.revision)
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3).saturating_mul(4));
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((n >> 18) & 0x3f) as usize]));
        out.push(char::from(TABLE[((n >> 12) & 0x3f) as usize]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((n >> 6) & 0x3f) as usize]));
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[(n & 0x3f) as usize]));
        }
    }
    out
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

#[test]
fn cli_playbook_lifecycle_invalidation_forgetting_and_uniform_scope_masking() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let _ws = mneme_store::Workspace::create(&root, ws_config())?;
    let root_str = root.to_str().ok_or_else(|| fail("root utf8"))?;

    let alpha = scope("alpha")?;
    let beta = scope("beta")?;
    let dep_id = rid(0x10, 1);
    let secret_dep_id = rid(0x10, 2);
    let secret_dep_label = "FORGOTTEN-CONFIG-SECRET-TOKEN-999";
    let outcome_id = rid(0x11, 1);
    let beta_entity_id = rid(0x12, 1);

    commit_records(
        &root,
        &alpha,
        "seed-alpha-deps",
        vec![
            entity_draft(&alpha, dep_id, rev(0x10, 1), None, "config", "db-config-v1"),
            entity_draft(
                &alpha,
                secret_dep_id,
                rev(0x10, 2),
                None,
                "config",
                secret_dep_label,
            ),
            entity_draft(
                &alpha,
                outcome_id,
                rev(0x11, 1),
                None,
                "outcome",
                "drill-passed",
            ),
        ],
        Vec::new(),
    )?;
    commit_records(
        &root,
        &beta,
        "seed-beta-entity",
        vec![entity_draft(
            &beta,
            beta_entity_id,
            rev(0x12, 1),
            None,
            "config",
            "beta-private-config",
        )],
        Vec::new(),
    )?;

    // 1. Create a playbook in alpha pinning dep_id + secret_dep_id + outcome_id.
    let create_out = run_mneme(&[
        "playbook",
        "create",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--title",
        "Database Failover Runbook",
        "--actor",
        "sre-bot",
        "--trigger-tag",
        "failover.ncl",
        "--trigger-tag",
        "predicate:db_primary",
        "--precondition",
        "standby replica lag < 1s",
        "--step",
        "Promote standby to primary",
        "--step",
        "Verify write traffic succeeds",
        "--pin-dependency",
        &dep_id.to_hex(),
        "--pin-dependency",
        &secret_dep_id.to_hex(),
        "--outcome-evidence",
        &outcome_id.to_hex(),
        "--json",
    ])?;
    assert!(
        create_out.status.success(),
        "playbook create failed: {}",
        String::from_utf8_lossy(&create_out.stderr)
    );
    let created = parse_json(&create_out.stdout)?;
    assert_eq!(created["playbook"]["version"], 1);
    assert_eq!(created["playbook"]["eligibility"]["status"], "active");
    let playbook_id = created["playbook"]["playbookId"]
        .as_str()
        .ok_or_else(|| fail("missing playbookId"))?
        .to_owned();

    // 2. List active playbooks in alpha -> finds v1 Active.
    let list_out = run_mneme(&[
        "playbook",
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
    assert_eq!(listed["playbooks"][0]["playbookId"], playbook_id);

    // 3. Cross-scope inspect & cross-scope pin-dependency return UNIFORM errors (zero oracle!).
    let missing_id = rid(0xEE, 99).to_hex();
    let cross_inspect = run_mneme(&[
        "playbook",
        "inspect",
        "--workspace",
        root_str,
        "--scope",
        BETA,
        "--playbook",
        &playbook_id,
        "--json",
    ])?;
    let missing_inspect = run_mneme(&[
        "playbook",
        "inspect",
        "--workspace",
        root_str,
        "--scope",
        BETA,
        "--playbook",
        &missing_id,
        "--json",
    ])?;
    assert!(!cross_inspect.status.success());
    assert!(!missing_inspect.status.success());
    assert_eq!(
        String::from_utf8_lossy(&cross_inspect.stderr),
        String::from_utf8_lossy(&missing_inspect.stderr),
        "cross-scope inspect leaked existence oracle"
    );

    let cross_pin = run_mneme(&[
        "playbook",
        "create",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--title",
        "Bad Cross-Scope Pin",
        "--step",
        "Should fail",
        "--pin-dependency",
        &beta_entity_id.to_hex(),
    ])?;
    let missing_pin = run_mneme(&[
        "playbook",
        "create",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--title",
        "Bad Missing Pin",
        "--step",
        "Should fail",
        "--pin-dependency",
        &missing_id,
    ])?;
    assert!(!cross_pin.status.success());
    assert!(!missing_pin.status.success());
    assert_eq!(
        String::from_utf8_lossy(&cross_pin.stderr),
        String::from_utf8_lossy(&missing_pin.stderr),
        "cross-scope pin-dependency leaked existence oracle"
    );

    // 4. Modify pinned dependency dep_id -> playbook becomes NeedsReverification.
    commit_records(
        &root,
        &alpha,
        "update-dep-v2",
        vec![entity_draft(
            &alpha,
            dep_id,
            rev(0x10, 10),
            Some(rev(0x10, 1)),
            "config",
            "db-config-v2",
        )],
        Vec::new(),
    )?;

    // Default `list` hides inactive; `--include-inactive` shows it as needs-reverification.
    let active_list = parse_json(
        &run_mneme(&[
            "playbook",
            "list",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(active_list["totalCount"], 0);
    let all_list = parse_json(
        &run_mneme(&[
            "playbook",
            "list",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--include-inactive",
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(all_list["totalCount"], 1);
    assert_eq!(
        all_list["playbooks"][0]["eligibility"]["status"],
        "needs-reverification"
    );

    // Inspect with --history reports dependency-revision-changed and preserves v1.
    let stale_inspect = parse_json(
        &run_mneme(&[
            "playbook",
            "inspect",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--playbook",
            &playbook_id,
            "--history",
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(
        stale_inspect["playbook"]["eligibility"]["status"],
        "needs-reverification"
    );
    assert_eq!(
        stale_inspect["playbook"]["eligibility"]["reasons"][0]["kind"],
        "dependency-revision-changed"
    );
    assert_eq!(
        stale_inspect["playbook"]["eligibility"]["reasons"][0]["recordId"],
        dep_id.to_hex()
    );
    assert_eq!(stale_inspect["historyCount"], 1);

    // 5. Reverify restores Active as v2 and preserves v1 in history!
    let reverify_out = run_mneme(&[
        "playbook",
        "reverify",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--playbook",
        &playbook_id,
        "--actor",
        "sre-reviewer",
        "--json",
    ])?;
    assert!(
        reverify_out.status.success(),
        "reverify failed: {}",
        String::from_utf8_lossy(&reverify_out.stderr)
    );
    let reverified = parse_json(&reverify_out.stdout)?;
    assert_eq!(reverified["previousVersion"], 1);
    assert_eq!(reverified["playbook"]["version"], 2);
    assert_eq!(reverified["playbook"]["eligibility"]["status"], "active");

    let hist_out = parse_json(
        &run_mneme(&[
            "playbook",
            "inspect",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--playbook",
            &playbook_id,
            "--history",
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(hist_out["historyCount"], 2);
    assert_eq!(hist_out["history"][0]["version"], 1);
    assert_eq!(hist_out["history"][1]["version"], 2);

    // 6. Forget secret_dep_id -> triggers NeedsReverification (dependency-erased) with ZERO byte leakage!
    forget_record(&root, &alpha, secret_dep_id, "entity", "forget-secret-dep")?;
    let erased_inspect_out = run_mneme(&[
        "playbook",
        "inspect",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--playbook",
        &playbook_id,
        "--history",
        "--json",
    ])?;
    assert!(erased_inspect_out.status.success());
    let erased_stdout = String::from_utf8_lossy(&erased_inspect_out.stdout);
    assert!(
        !erased_stdout.contains(secret_dep_label),
        "forgotten dependency secret leaked in inspect output: {erased_stdout}"
    );
    let erased_inspect: serde_json::Value = serde_json::from_str(&erased_stdout)?;
    assert_eq!(
        erased_inspect["playbook"]["eligibility"]["status"],
        "needs-reverification"
    );
    assert_eq!(
        erased_inspect["playbook"]["eligibility"]["reasons"][0]["kind"],
        "dependency-erased"
    );
    assert_eq!(
        erased_inspect["playbook"]["eligibility"]["reasons"][0]["recordId"],
        secret_dep_id.to_hex()
    );

    // 7. Retract playbook -> marks v3 Retracted while preserving v1, v2, v3 history.
    let retract_out = run_mneme(&[
        "playbook",
        "retract",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--playbook",
        &playbook_id,
        "--actor",
        "sre-lead",
        "--reason",
        "superseded by automated failover",
        "--json",
    ])?;
    assert!(
        retract_out.status.success(),
        "retract failed: {}",
        String::from_utf8_lossy(&retract_out.stderr)
    );
    let retracted = parse_json(&retract_out.stdout)?;
    assert_eq!(retracted["playbook"]["version"], 3);
    assert_eq!(retracted["playbook"]["eligibility"]["status"], "retracted");
    assert_eq!(retracted["reason"], "superseded by automated failover");

    let final_hist = parse_json(
        &run_mneme(&[
            "playbook",
            "inspect",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--playbook",
            &playbook_id,
            "--history",
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(final_hist["historyCount"], 3);
    assert_eq!(final_hist["history"][2]["lifecycle"], "retracted");
    Ok(())
}

#[test]
fn cli_watch_poll_all_kinds_scope_isolation_and_zero_erasure_leakage() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let _ws = mneme_store::Workspace::create(&root, ws_config())?;
    let root_str = root.to_str().ok_or_else(|| fail("root utf8"))?;

    let alpha = scope("alpha")?;
    let beta = scope("beta")?;

    let dep_id = rid(0x20, 1);
    let subj_id = rid(0x21, 1);
    let beta_subj = rid(0x22, 1);
    let alert_id = rid(0x23, 1);
    let secret_entity_id = rid(0x24, 1);
    let secret_label = "SUPER-SECRET-WATCH-PAYLOAD-XYZ";

    // Seed initial entities in alpha and beta.
    commit_records(
        &root,
        &alpha,
        "seed-alpha",
        vec![
            entity_draft(&alpha, dep_id, rev(0x20, 1), None, "config", "cfg-v1"),
            entity_draft(&alpha, subj_id, rev(0x21, 1), None, "service", "payments"),
        ],
        Vec::new(),
    )?;
    commit_records(
        &root,
        &beta,
        "seed-beta",
        vec![entity_draft(
            &beta,
            beta_subj,
            rev(0x22, 1),
            None,
            "service",
            "beta-payments",
        )],
        Vec::new(),
    )?;

    // Create an active playbook pinning dep_id.
    let created = parse_json(
        &run_mneme(&[
            "playbook",
            "create",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--title",
            "Payments Watch Runbook",
            "--step",
            "Drain payments queue",
            "--pin-dependency",
            &dep_id.to_hex(),
            "--json",
        ])?
        .stdout,
    )?;
    let playbook_id = created["playbook"]["playbookId"]
        .as_str()
        .ok_or_else(|| fail("playbookId"))?
        .to_owned();
    let baseline_rev = created["workspaceRevision"]
        .as_str()
        .ok_or_else(|| fail("workspaceRevision"))?
        .to_owned();

    // 1. Non-matching & foreign-scope commits produce ZERO deltas for alpha watches.
    commit_records(
        &root,
        &beta,
        "beta-alert-and-conflict",
        vec![entity_draft(
            &beta,
            rid(0x29, 1),
            rev(0x29, 1),
            None,
            "alert",
            "beta-only-alert",
        )],
        Vec::new(),
    )?;
    commit_accepted_assertion(&root, &beta, beta_subj, "status", "ok", 1)?;
    commit_accepted_assertion(&root, &beta, beta_subj, "status", "degraded", 2)?;

    for (kind, entity_opt) in [
        ("playbook-invalidation", None),
        ("conflict", None),
        ("entity-touch", Some("alert")),
    ] {
        let mut args = vec![
            "watch",
            "poll",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--kind",
            kind,
            "--since-revision",
            &baseline_rev,
            "--json",
        ];
        if let Some(ent) = entity_opt {
            args.push("--entity");
            args.push(ent);
        }
        let out = run_mneme(&args)?;
        assert!(
            out.status.success(),
            "watch poll {kind} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let polled = parse_json(&out.stdout)?;
        assert_eq!(
            polled["notificationCount"], 0,
            "foreign-scope commit triggered alpha watch {kind}: {polled}"
        );
    }

    // 2. Playbook invalidation watch fires when pinned dep_id is updated, clears on reverify.
    let before_dep_update = open_ws(&root)?.current_revision()?.to_hex();
    commit_records(
        &root,
        &alpha,
        "update-dep-watch",
        vec![entity_draft(
            &alpha,
            dep_id,
            rev(0x20, 2),
            Some(rev(0x20, 1)),
            "config",
            "cfg-v2",
        )],
        Vec::new(),
    )?;
    let pb_poll = parse_json(
        &run_mneme(&[
            "watch",
            "poll",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--kind",
            "playbook-invalidation",
            "--since-revision",
            &before_dep_update,
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(pb_poll["notificationCount"], 1);
    assert_eq!(
        pb_poll["notifications"][0]["delta"]["added"],
        serde_json::json!([[playbook_id, 1]])
    );
    let after_stale_cursor = pb_poll["cursorRevision"]
        .as_str()
        .ok_or_else(|| fail("cursorRevision"))?
        .to_owned();

    // Reverify playbook -> stale_playbook(playbook_id, 1) appears in `removed`!
    let rev_out = run_mneme(&[
        "playbook",
        "reverify",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--playbook",
        &playbook_id,
        "--json",
    ])?;
    assert!(rev_out.status.success());
    let pb_cleared = parse_json(
        &run_mneme(&[
            "watch",
            "poll",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--kind",
            "playbook-invalidation",
            "--since-revision",
            &after_stale_cursor,
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(pb_cleared["notificationCount"], 1);
    assert_eq!(
        pb_cleared["notifications"][0]["delta"]["removed"],
        serde_json::json!([[playbook_id, 1]])
    );

    // 3. Conflict watch fires when two accepted assertions disagree on (subj_id, "mode").
    let before_conflict = open_ws(&root)?.current_revision()?.to_hex();
    commit_accepted_assertion(&root, &alpha, subj_id, "mode", "active-active", 10)?;
    commit_accepted_assertion(&root, &alpha, subj_id, "mode", "active-passive", 11)?;
    let conflict_poll = parse_json(
        &run_mneme(&[
            "watch",
            "poll",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--kind",
            "conflict",
            "--since-revision",
            &before_conflict,
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(conflict_poll["notificationCount"], 1);
    let added_conflicts = conflict_poll["notifications"][0]["delta"]["added"]
        .as_array()
        .ok_or_else(|| fail("added conflicts array"))?;
    assert_eq!(added_conflicts.len(), 2);

    // 4. Entity-touch watch fires on exact RecordId AND entity-type, never leaks forgotten values.
    let before_alert = open_ws(&root)?.current_revision()?.to_hex();
    commit_records(
        &root,
        &alpha,
        "commit-alert-and-secret",
        vec![
            entity_draft(&alpha, alert_id, rev(0x23, 1), None, "alert", "disk-full"),
            entity_draft(
                &alpha,
                secret_entity_id,
                rev(0x24, 1),
                None,
                "secret_note",
                secret_label,
            ),
        ],
        Vec::new(),
    )?;
    let entity_id_poll = parse_json(
        &run_mneme(&[
            "watch",
            "poll",
            "--workspace",
            root_str,
            "--scope",
            ALPHA,
            "--kind",
            "entity-touch",
            "--entity",
            &alert_id.to_hex(),
            "--since-revision",
            &before_alert,
            "--json",
        ])?
        .stdout,
    )?;
    assert_eq!(entity_id_poll["notificationCount"], 1);
    assert_eq!(
        entity_id_poll["notifications"][0]["delta"]["added"],
        serde_json::json!([[alert_id.to_hex(), "disk-full"]])
    );

    // Forget secret_entity_id -> polling entity-touch never leaks secret_label.
    let before_forget = open_ws(&root)?.current_revision()?.to_hex();
    forget_record(&root, &alpha, secret_entity_id, "entity", "forget-secret")?;
    let after_forget_out = run_mneme(&[
        "watch",
        "poll",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--kind",
        "entity-touch",
        "--entity",
        "secret_note",
        "--since-revision",
        &before_forget,
        "--json",
    ])?;
    assert!(after_forget_out.status.success());
    let stdout_str = String::from_utf8_lossy(&after_forget_out.stdout);
    assert!(
        !stdout_str.contains(secret_label),
        "forgotten entity value leaked in CLI watch poll: {stdout_str}"
    );
    let baseline_after_forget_out = run_mneme(&[
        "watch",
        "poll",
        "--workspace",
        root_str,
        "--scope",
        ALPHA,
        "--kind",
        "entity-touch",
        "--entity",
        "secret_note",
        "--json",
    ])?;
    assert!(baseline_after_forget_out.status.success());
    let baseline_str = String::from_utf8_lossy(&baseline_after_forget_out.stdout);
    assert!(
        !baseline_str.contains(secret_label),
        "forgotten entity value leaked in baseline watch poll: {baseline_str}"
    );
    Ok(())
}

#[test]
fn agent_stdio_mcp_supports_playbooks_and_watches_with_scope_isolation() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let _ws = mneme_store::Workspace::create(&root, ws_config())?;
    let alpha = scope("alpha")?;
    let dep_id = rid(0x30, 1);

    commit_records(
        &root,
        &alpha,
        "seed-stdio-dep",
        vec![entity_draft(
            &alpha,
            dep_id,
            rev(0x30, 1),
            None,
            "config",
            "stdio-cfg-v1",
        )],
        Vec::new(),
    )?;

    let session_path = temp.path().join("stdio-session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "stdio-playbook-agent",
            "workspace_root": root,
            "scopes": [ALPHA]
        }))?,
    )?;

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
    let mut stdin = child.stdin.take().ok_or_else(|| fail("stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| fail("stdout"))?;
    let mut reader = std::io::BufReader::new(stdout);

    let mut send = |req: serde_json::Value| -> TestResult<serde_json::Value> {
        writeln!(stdin, "{req}")?;
        stdin.flush()?;
        let mut line = String::new();
        reader.read_line(&mut line)?;
        Ok(serde_json::from_str(line.trim())?)
    };

    // 1. Create playbook via MCP.
    let create_resp = send(mcp_tool_call(
        1,
        "mneme_playbook_create",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-pb-create",
            "scope": ALPHA,
            "title": "Stdio MCP Runbook",
            "steps": [{"instruction": "Check config", "verification": "checksum ok"}],
            "pin_dependencies": [dep_id.to_hex()]
        }),
    ))?;
    assert_eq!(create_resp["result"]["isError"], false, "{create_resp}");
    let created = tool_text_json(&create_resp)?;
    let playbook_id = created["playbook"]["playbookId"]
        .as_str()
        .ok_or_else(|| fail("playbookId"))?
        .to_owned();
    let baseline_cursor = created["workspaceRevision"]
        .as_str()
        .ok_or_else(|| fail("workspaceRevision"))?
        .to_owned();

    // 2. List and inspect via MCP.
    let list_resp = send(mcp_tool_call(
        2,
        "mneme_playbook_list",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-pb-list",
            "scope": ALPHA
        }),
    ))?;
    assert_eq!(list_resp["result"]["isError"], false);
    assert_eq!(tool_text_json(&list_resp)?["totalCount"], 1);

    // 3. Cross-scope list & watch poll denied.
    let denied_list = send(mcp_tool_call(
        3,
        "mneme_playbook_list",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-pb-denied",
            "scope": BETA
        }),
    ))?;
    assert_eq!(denied_list["result"]["isError"], true);

    let denied_watch = send(mcp_tool_call(
        4,
        "mneme_watch_poll",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-watch-denied",
            "scope": BETA,
            "kind": "playbook-invalidation"
        }),
    ))?;
    assert_eq!(denied_watch["result"]["isError"], true);

    // 4. Modify pinned dependency externally -> watch poll + inspect report invalidation!
    commit_records(
        &root,
        &alpha,
        "stdio-dep-v2",
        vec![entity_draft(
            &alpha,
            dep_id,
            rev(0x30, 2),
            Some(rev(0x30, 1)),
            "config",
            "stdio-cfg-v2",
        )],
        Vec::new(),
    )?;

    let watch_resp = send(mcp_tool_call(
        5,
        "mneme_watch_poll",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-watch-stale",
            "scope": ALPHA,
            "kind": "playbook-invalidation",
            "since_revision": baseline_cursor
        }),
    ))?;
    assert_eq!(watch_resp["result"]["isError"], false, "{watch_resp}");
    let watched = tool_text_json(&watch_resp)?;
    assert_eq!(watched["notificationCount"], 1);
    assert_eq!(
        watched["notifications"][0]["delta"]["added"],
        serde_json::json!([[playbook_id, 1]])
    );

    // 5. Reverify via MCP -> restores Active as v2, preserving v1 in history!
    let reverify_resp = send(mcp_tool_call(
        6,
        "mneme_playbook_reverify",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-pb-reverify",
            "scope": ALPHA,
            "playbook_id": playbook_id
        }),
    ))?;
    assert_eq!(reverify_resp["result"]["isError"], false, "{reverify_resp}");
    let reverified = tool_text_json(&reverify_resp)?;
    assert_eq!(reverified["playbook"]["version"], 2);
    assert_eq!(reverified["playbook"]["eligibility"]["status"], "active");

    let inspect_resp = send(mcp_tool_call(
        7,
        "mneme_playbook_inspect",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "stdio-pb-inspect",
            "scope": ALPHA,
            "playbook_id": playbook_id,
            "history": true
        }),
    ))?;
    assert_eq!(inspect_resp["result"]["isError"], false);
    let inspected = tool_text_json(&inspect_resp)?;
    assert_eq!(inspected["historyCount"], 2);
    assert_eq!(inspected["playbook"]["eligibility"]["status"], "active");

    drop(stdin);
    let status = child.wait()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn mnemed_enforces_capabilities_scope_isolation_and_erasure_fenced_watches() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let _ws = mneme_store::Workspace::create(&root, ws_config())?;
    let alpha = scope("alpha")?;
    let beta = scope("beta")?;

    let dep_id = rid(0x40, 1);
    let dep_secret_label = "DAEMON-SECRET-DEP-VALUE-777";
    let secret_entity_id = rid(0x41, 1);
    let secret_entity_label = "DAEMON-SECRET-ENTITY-VALUE-888";

    commit_records(
        &root,
        &alpha,
        "seed-daemon-alpha",
        vec![
            entity_draft(
                &alpha,
                dep_id,
                rev(0x40, 1),
                None,
                "config",
                dep_secret_label,
            ),
            entity_draft(
                &alpha,
                secret_entity_id,
                rev(0x41, 1),
                None,
                "secret_note",
                secret_entity_label,
            ),
        ],
        Vec::new(),
    )?;

    let session_path = temp.path().join("session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "daemon-playbook-agent",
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

    let root_key = iroh::SecretKey::from_bytes(&[31_u8; 32]);
    let alpha_write_key = iroh::SecretKey::from_bytes(&[32_u8; 32]);
    let alpha_read_key = iroh::SecretKey::from_bytes(&[33_u8; 32]);
    let beta_write_key = iroh::SecretKey::from_bytes(&[34_u8; 32]);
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

    // 1. tools/list advertises all 4 playbook tools and mneme_watch_poll.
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
        "mneme_playbook_create",
        "mneme_playbook_list",
        "mneme_playbook_inspect",
        "mneme_playbook_reverify",
        "mneme_watch_poll",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == expected),
            "missing daemon tool {expected}"
        );
    }

    // 2. ReadOnly token DENIED on mneme_playbook_create and mneme_playbook_reverify.
    let (status, ro_create) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            2,
            "mneme_playbook_create",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "ro-pb-create",
                "scope": ALPHA,
                "title": "ReadOnly Must Fail",
                "steps": ["nope"]
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(ro_create["result"]["isError"], true);

    // 3. Write token creates a playbook pinning dep_id in ALPHA.
    let (status, create_resp) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            3,
            "mneme_playbook_create",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-pb-create",
                "scope": ALPHA,
                "title": "Daemon Guarded Runbook",
                "steps": ["Execute guarded step"],
                "pin_dependencies": [dep_id.to_hex()]
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(create_resp["result"]["isError"], false, "{create_resp}");
    let created = tool_text_json(&create_resp)?;
    let playbook_id = created["playbook"]["playbookId"]
        .as_str()
        .ok_or_else(|| fail("playbookId"))?
        .to_owned();

    // 4. ReadOnly token CAN list & inspect in ALPHA, and CANNOT reverify.
    let (_, ro_list) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            4,
            "mneme_playbook_list",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "ro-pb-list",
                "scope": ALPHA
            }),
        ),
    )?;
    assert_eq!(ro_list["result"]["isError"], false, "{ro_list}");
    assert_eq!(tool_text_json(&ro_list)?["totalCount"], 1);

    let (_, ro_reverify) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            5,
            "mneme_playbook_reverify",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "ro-pb-reverify",
                "scope": ALPHA,
                "playbook_id": playbook_id
            }),
        ),
    )?;
    assert_eq!(ro_reverify["result"]["isError"], true);

    // 5. Beta write token CANNOT inspect ALPHA's playbook in BETA (uniform missing error, zero oracle!)
    //    and CANNOT inspect ALPHA directly (denied).
    let missing_id = rid(0xEE, 77).to_hex();
    let (_, beta_probe_existing) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_beta_write,
        &mcp_tool_call(
            6,
            "mneme_playbook_inspect",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "beta-probe-1",
                "scope": BETA,
                "playbook_id": playbook_id
            }),
        ),
    )?;
    let (_, beta_probe_missing) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_beta_write,
        &mcp_tool_call(
            7,
            "mneme_playbook_inspect",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "beta-probe-2",
                "scope": BETA,
                "playbook_id": missing_id
            }),
        ),
    )?;
    assert_eq!(beta_probe_existing["result"]["isError"], true);
    assert_eq!(beta_probe_missing["result"]["isError"], true);
    assert_eq!(
        beta_probe_existing["result"]["content"][0]["text"],
        beta_probe_missing["result"]["content"][0]["text"],
        "cross-scope MCP inspect leaked existence oracle"
    );

    let (_, beta_cross_scope) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_beta_write,
        &mcp_tool_call(
            8,
            "mneme_watch_poll",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "beta-watch-alpha",
                "scope": ALPHA,
                "kind": "entity-touch"
            }),
        ),
    )?;
    assert_eq!(beta_cross_scope["result"]["isError"], true);

    // 6. Warm WatchCache on mnemed: prime entity-touch & playbook-invalidation, then forget BOTH!
    let (_, prime_entity) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            9,
            "mneme_watch_poll",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "prime-entity",
                "scope": ALPHA,
                "kind": "entity-touch",
                "entity_id": "secret_note"
            }),
        ),
    )?;
    assert_eq!(prime_entity["result"]["isError"], false, "{prime_entity}");
    let prime_entity_json = tool_text_json(&prime_entity)?;
    assert_eq!(prime_entity_json["notificationCount"], 1);
    let entity_cursor = prime_entity_json["cursorRevision"]
        .as_str()
        .ok_or_else(|| fail("entity_cursor"))?
        .to_owned();

    let (_, prime_pb) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            10,
            "mneme_watch_poll",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "prime-pb",
                "scope": ALPHA,
                "kind": "playbook-invalidation"
            }),
        ),
    )?;
    assert_eq!(prime_pb["result"]["isError"], false, "{prime_pb}");
    let prime_pb_json = tool_text_json(&prime_pb)?;
    assert_eq!(prime_pb_json["notificationCount"], 0);
    let pb_cursor = prime_pb_json["cursorRevision"]
        .as_str()
        .ok_or_else(|| fail("pb_cursor"))?
        .to_owned();

    // Forget secret_entity_id and dep_id.
    forget_record(
        &root,
        &alpha,
        secret_entity_id,
        "entity",
        "daemon-forget-entity",
    )?;
    forget_record(&root, &alpha, dep_id, "entity", "daemon-forget-dep")?;

    // Poll entity-touch from entity_cursor -> erasure_fenced=true, fencedRetractions=1, ZERO leak!
    let (_, fenced_entity) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            11,
            "mneme_watch_poll",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "fenced-entity",
                "scope": ALPHA,
                "kind": "entity-touch",
                "entity_id": "secret_note",
                "since_revision": entity_cursor
            }),
        ),
    )?;
    assert_eq!(fenced_entity["result"]["isError"], false, "{fenced_entity}");
    let fenced_entity_str = fenced_entity.to_string();
    assert!(
        !fenced_entity_str.contains(secret_entity_label),
        "forgotten entity leaked across mnemed watch erasure barrier: {fenced_entity_str}"
    );
    let fenced_entity_json = tool_text_json(&fenced_entity)?;
    assert_eq!(fenced_entity_json["notificationCount"], 1);
    assert_eq!(
        fenced_entity_json["notifications"][0]["delta"]["erasureFenced"],
        true
    );
    assert_eq!(
        fenced_entity_json["notifications"][0]["delta"]["fencedRetractions"],
        1
    );
    assert_eq!(
        fenced_entity_json["notifications"][0]["delta"]["removed"],
        serde_json::json!([])
    );

    // Poll playbook-invalidation from pb_cursor -> erasure_fenced=true, stale_playbook fires, ZERO dep leak!
    let (_, fenced_pb) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_read,
        &mcp_tool_call(
            12,
            "mneme_watch_poll",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "fenced-pb",
                "scope": ALPHA,
                "kind": "playbook-invalidation",
                "since_revision": pb_cursor
            }),
        ),
    )?;
    assert_eq!(fenced_pb["result"]["isError"], false, "{fenced_pb}");
    let fenced_pb_str = fenced_pb.to_string();
    assert!(
        !fenced_pb_str.contains(dep_secret_label),
        "forgotten dependency leaked in mnemed playbook invalidation watch: {fenced_pb_str}"
    );
    let fenced_pb_json = tool_text_json(&fenced_pb)?;
    assert_eq!(fenced_pb_json["notificationCount"], 1);
    assert_eq!(
        fenced_pb_json["notifications"][0]["delta"]["erasureFenced"],
        true
    );
    assert_eq!(
        fenced_pb_json["notifications"][0]["delta"]["added"],
        serde_json::json!([[playbook_id, 1]])
    );

    // 7. Reverify with cleared dependencies via write token -> restores Active as v2!
    let (_, write_reverify) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_alpha_write,
        &mcp_tool_call(
            13,
            "mneme_playbook_reverify",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "aw-pb-reverify",
                "scope": ALPHA,
                "playbook_id": playbook_id,
                "pin_dependencies": []
            }),
        ),
    )?;
    assert_eq!(
        write_reverify["result"]["isError"], false,
        "{write_reverify}"
    );
    let reverified = tool_text_json(&write_reverify)?;
    assert_eq!(reverified["playbook"]["version"], 2);
    assert_eq!(reverified["playbook"]["eligibility"]["status"], "active");
    Ok(())
}
