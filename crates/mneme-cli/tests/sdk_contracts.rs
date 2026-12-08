//! Cross-language SDK contract vectors and live `mnemed` capability-scoping tests (#176).
//!
//! 1. Verifies `sdks/contract-vectors/v1/vectors.json` against `mneme_core`,
//!    `mneme_api`, and `mneme_sync` canonical encodings (zero drift between Rust,
//!    Python, and TypeScript SDKs).
//! 2. Exercises live `mnemed` (Unix socket + loopback Streamable HTTP) with
//!    `mneme_compile_context`, `mneme_recall`, `record`, and attenuated
//!    `mneme.sync-capability.v1` tokens + live `RevocationSet` CRDT enforcement,
//!    proving missing, tampered, expired, revoked, over-scoped, and
//!    under-authorized tokens are rejected BEFORE any read or write reaches the store.

use std::io::{BufRead as _, Read as _, Write as _};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const ALPHA: &str = "project:alpha";
const BETA: &str = "project:beta";
const VAULT: &str = "sdk-vault";
const AT: &str = "2026-01-01T00:00:00Z";
const FIXED_NANOS: i64 = 1_767_225_600_000_000_000;
const IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

fn fail(message: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    message.into().into()
}

fn sym(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

fn id_record(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn id_rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn id_ws(byte: u8) -> mneme_core::WorkspaceRevisionId {
    mneme_core::WorkspaceRevisionId::from_bytes([byte; 16])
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

fn command_doc(request_id: &str, operation: &str, payload: mneme_core::Value) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            sym("format"),
            mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
        ),
        (
            sym("version"),
            mneme_core::Value::integer(mneme_api::COMMAND_VERSION),
        ),
        (sym("request-id"), mneme_core::Value::string(request_id)),
        (sym("operation"), mneme_core::Value::symbol(operation)),
        (sym("payload"), payload),
    ])
}

fn build_contract_vectors() -> TestResult<serde_json::Value> {
    let scope_alpha = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "alpha")?;
    let base_rev = id_ws(0xaa);
    let ep_id = id_record(0x11);
    let ep_rev = id_rev(0x12);
    let cp_id = id_record(0x21);
    let cp_rev = id_rev(0x22);
    let assert_id = id_record(0x31);
    let decision_id = id_record(0x41);
    let decision_rev = id_rev(0x42);
    let revised_rev = id_rev(0x43);
    let source_id = id_record(0x51);
    let ts = mneme_core::Timestamp::from_nanos(FIXED_NANOS);

    // 1. Preserves value vectors covering all 11 tags.
    let all_tags_value = mneme_core::Value::symbol_dictionary([
        (sym("bool-true"), mneme_core::Value::Boolean(true)),
        (sym("bool-false"), mneme_core::Value::Boolean(false)),
        (
            sym("double-neg-zero"),
            mneme_core::Value::Double(mneme_core::Double::from_bits(0x8000_0000_0000_0000)),
        ),
        (
            sym("double-pi"),
            mneme_core::Value::Double(mneme_core::Double::from_bits(
                std::f64::consts::PI.to_bits(),
            )),
        ),
        (sym("int-neg"), mneme_core::Value::integer(-42_i64)),
        (
            sym("int-big"),
            mneme_core::Value::SignedInteger(mneme_core::SignedInteger::new(
                "1234567890123456789012345678901234567890".parse()?,
            )),
        ),
        (sym("string"), mneme_core::Value::string("hello mneme")),
        (sym("symbol"), mneme_core::Value::symbol("hello mneme")),
        (
            sym("bytes"),
            mneme_core::Value::bytes(vec![0x00, 0x01, 0xfe, 0xff]),
        ),
        (
            sym("record"),
            mneme_core::Value::record_named(
                "tag-sample",
                vec![
                    mneme_core::Value::symbol("alpha"),
                    mneme_core::Value::integer(7_i64),
                ],
            ),
        ),
        (
            sym("sequence"),
            mneme_core::Value::sequence(vec![
                mneme_core::Value::string("one"),
                mneme_core::Value::symbol("two"),
            ]),
        ),
        (
            sym("set"),
            mneme_core::Value::set([
                mneme_core::Value::symbol("a"),
                mneme_core::Value::symbol("b"),
            ]),
        ),
        (
            sym("embedded"),
            mneme_core::Value::Embedded(Box::new(mneme_core::Value::string("inner"))),
        ),
    ]);

    // 2. Canonical mneme.agent-command v1 documents validated by ApiCommand::from_value.
    let ep_env = mneme_core::RecordEnvelope {
        schema_version: 1,
        kind: mneme_core::RecordKind::Episode,
        record_id: ep_id,
        revision_id: ep_rev,
        predecessor: None,
        scope: scope_alpha.clone(),
        recorded: mneme_core::RecordedTime::new(ts, 0),
        payload: mneme_core::Payload::new([
            (sym("actor"), mneme_core::Value::string("hook:claude-code")),
            (
                sym("episode-type"),
                mneme_core::Value::symbol("verification"),
            ),
            (
                sym("occurred"),
                mneme_core::ValidTime::instant(ts).to_value(),
            ),
            (
                sym("summary"),
                mneme_core::Value::string("cargo test passed (42/42)"),
            ),
        ]),
    };
    let ep_ref = mneme_core::Reference::local(ep_id, mneme_core::RecordKind::Episode).to_value();
    let cp_env = mneme_core::RecordEnvelope {
        schema_version: 1,
        kind: mneme_core::RecordKind::Checkpoint,
        record_id: cp_id,
        revision_id: cp_rev,
        predecessor: None,
        scope: scope_alpha.clone(),
        recorded: mneme_core::RecordedTime::new(ts, 0),
        payload: mneme_core::Payload::new([
            (sym("goal"), mneme_core::Value::string("ship wave 4 sdks")),
            (sym("state"), mneme_core::Value::symbol("completed")),
            (sym("episodes"), mneme_core::Value::set([ep_ref.clone()])),
            (sym("verified-outcomes"), mneme_core::Value::set([ep_ref])),
            (sym("note"), mneme_core::Value::string("all gates green")),
        ]),
    };

    let cmd_capabilities = command_doc(
        "vec-cap-1",
        "capabilities",
        mneme_core::Value::symbol_dictionary([]),
    );
    let cmd_recall = command_doc(
        "vec-recall-1",
        "recall",
        mneme_core::Value::symbol_dictionary([
            (sym("scope"), scope_alpha.to_value()),
            (sym("query"), mneme_core::Value::string("wave 4 sdks")),
            (sym("at"), mneme_core::Value::string(AT)),
            (sym("temporal"), mneme_core::Value::symbol("current")),
            (
                sym("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
            ),
            (sym("max-items"), mneme_core::Value::integer(8_i64)),
            (
                sym("max-context-bytes"),
                mneme_core::Value::integer(4096_i64),
            ),
            (sym("max-quote-bytes"), mneme_core::Value::integer(1024_i64)),
            (sym("max-time-ms"), mneme_core::Value::integer(500_i64)),
        ]),
    );
    let cmd_record = command_doc(
        "vec-record-1",
        "record",
        mneme_core::Value::symbol_dictionary([
            (sym("scope"), scope_alpha.to_value()),
            (sym("base-revision"), base_rev.to_value()),
            (
                sym("idempotency-key"),
                mneme_core::Value::string("vec-idem-record"),
            ),
            (
                sym("records"),
                mneme_core::Value::sequence(vec![ep_env.to_value(), cp_env.to_value()]),
            ),
        ]),
    );
    let cmd_explain = command_doc(
        "vec-explain-1",
        "explain",
        mneme_core::Value::symbol_dictionary([
            (sym("scope"), scope_alpha.to_value()),
            (sym("assertion"), assert_id.to_value()),
            (sym("max-nodes"), mneme_core::Value::integer(32_i64)),
            (
                sym("max-excerpt-bytes"),
                mneme_core::Value::integer(2048_i64),
            ),
        ]),
    );
    let cmd_revise = command_doc(
        "vec-revise-1",
        "revise",
        mneme_core::Value::symbol_dictionary([
            (sym("scope"), scope_alpha.to_value()),
            (sym("base-revision"), base_rev.to_value()),
            (
                sym("idempotency-key"),
                mneme_core::Value::string("vec-idem-revise"),
            ),
            (sym("assertion"), assert_id.to_value()),
            (sym("action"), mneme_core::Value::symbol("dispute")),
            (
                sym("rationale"),
                mneme_core::Value::string("contradicted by benchmark"),
            ),
            (sym("decision"), decision_id.to_value()),
            (sym("decision-revision"), decision_rev.to_value()),
            (sym("revised-revision"), revised_rev.to_value()),
        ]),
    );
    let cmd_resume = command_doc(
        "vec-resume-1",
        "resume",
        mneme_core::Value::symbol_dictionary([
            (sym("scope"), scope_alpha.to_value()),
            (sym("checkpoint"), cp_id.to_value()),
        ]),
    );
    let cmd_forget = command_doc(
        "vec-forget-1",
        "forget",
        mneme_core::Value::symbol_dictionary([
            (sym("scope"), scope_alpha.to_value()),
            (sym("base-revision"), base_rev.to_value()),
            (
                sym("idempotency-key"),
                mneme_core::Value::string("vec-idem-forget"),
            ),
            (
                sym("selector"),
                mneme_core::Value::symbol_dictionary([
                    (sym("kind"), mneme_core::Value::symbol("source")),
                    (sym("target"), source_id.to_value()),
                ]),
            ),
        ]),
    );

    // Every canonical command MUST validate through `mneme_api::ApiCommand::from_value`.
    for (name, value) in [
        ("capabilities", &cmd_capabilities),
        ("recall", &cmd_recall),
        ("record", &cmd_record),
        ("explain", &cmd_explain),
        ("revise", &cmd_revise),
        ("resume", &cmd_resume),
        ("forget", &cmd_forget),
    ] {
        let parsed = mneme_api::ApiCommand::from_value(value).map_err(|err| {
            fail(format!(
                "command vector {name} failed Rust validation: {err:?}"
            ))
        })?;
        assert_eq!(parsed.operation(), name);
    }

    Ok(serde_json::json!({
        "format": "mneme.sdk-contract-vectors",
        "version": 1,
        "preserves": {
            "allTags": mneme_core::encode_document(&all_tags_value),
            "invalidDocuments": [
                {
                    "name": "duplicate_json_key",
                    "text": "{\"format\":\"mneme.preserves-tagged-json\",\"version\":1,\"value\":{\"t\":\"string\",\"v\":\"a\",\"v\":\"b\"}}"
                },
                {
                    "name": "uppercase_double_bits",
                    "text": "{\"format\":\"mneme.preserves-tagged-json\",\"version\":1,\"value\":{\"t\":\"double\",\"bits\":\"3FF0000000000000\"}}"
                },
                {
                    "name": "unknown_tag",
                    "text": "{\"format\":\"mneme.preserves-tagged-json\",\"version\":1,\"value\":{\"t\":\"bogus\",\"v\":1}}"
                },
                {
                    "name": "wrong_version",
                    "text": "{\"format\":\"mneme.preserves-tagged-json\",\"version\":2,\"value\":{\"t\":\"bool\",\"v\":true}}"
                },
                {
                    "name": "extra_field",
                    "text": "{\"format\":\"mneme.preserves-tagged-json\",\"version\":1,\"value\":{\"t\":\"bool\",\"v\":true,\"extra\":1}}"
                }
            ]
        },
        "commands": {
            "capabilities": mneme_core::encode_document(&cmd_capabilities),
            "recall": mneme_core::encode_document(&cmd_recall),
            "record": mneme_core::encode_document(&cmd_record),
            "explain": mneme_core::encode_document(&cmd_explain),
            "revise": mneme_core::encode_document(&cmd_revise),
            "resume": mneme_core::encode_document(&cmd_resume),
            "forget": mneme_core::encode_document(&cmd_forget)
        },
        "mcpTools": {
            "mneme_recall": {
                "contract_version": 1,
                "request_id": "vec-mcp-recall-1",
                "scope": ALPHA,
                "query": "wave 4 sdks",
                "at": AT,
                "temporal": "current",
                "modes": ["lexical"],
                "max_items": 8,
                "max_context_bytes": 4096,
                "max_quote_bytes": 1024,
                "max_time_ms": 500
            },
            "mneme_compile_context": {
                "contract_version": 1,
                "request_id": "vec-mcp-ctx-1",
                "scope": ALPHA,
                "task": "verify wave 4 sdks",
                "as_of": AT,
                "token_budget": 1024,
                "max_bytes": 4096
            }
        }
    }))
}

#[test]
fn contract_vectors_file_matches_rust_canonical_encodings() -> TestResult {
    let expected = build_contract_vectors()?;
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| fail("cannot resolve workspace root"))?;
    let vectors_path = repo_root.join("sdks/contract-vectors/v1/vectors.json");
    if std::env::var_os("UPDATE_SDK_VECTORS").is_some() {
        if let Some(parent) = vectors_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            &vectors_path,
            format!("{}\n", serde_json::to_string_pretty(&expected)?),
        )?;
    }
    let raw = std::fs::read_to_string(&vectors_path)?;
    let actual: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!(
        actual, expected,
        "sdks/contract-vectors/v1/vectors.json drifted from Rust canonical output"
    );
    Ok(())
}

struct RunningDaemon {
    child: std::process::Child,
    socket: std::path::PathBuf,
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
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mnemed"))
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
    Ok(RunningDaemon {
        child,
        socket: socket.to_path_buf(),
        http,
        token,
    })
}

fn unix_call(socket: &std::path::Path, frame: &serde_json::Value) -> TestResult<serde_json::Value> {
    let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    writeln!(stream, "{frame}")?;
    stream.flush()?;
    let mut line = String::new();
    std::io::BufReader::new(stream).read_line(&mut line)?;
    Ok(serde_json::from_str(line.trim())?)
}

fn http_post_mcp(
    addr: &str,
    bearer: &str,
    capability: Option<&str>,
    body: &serde_json::Value,
) -> TestResult<(u16, String)> {
    let payload = body.to_string();
    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    if let Some(cap) = capability {
        req.push_str(&format!("X-Mneme-Capability: {cap}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(&payload);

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
    Ok((status, body_text.to_owned()))
}

fn daemon_counters(socket: &std::path::Path) -> TestResult<(u64, u64, u64)> {
    let resp = unix_call(socket, &serde_json::json!({ "v": 1, "op": "status" }))?;
    assert_eq!(resp["ok"], true);
    let st = &resp["status"];
    Ok((
        st["coldReads"].as_u64().ok_or_else(|| fail("coldReads"))?,
        st["warmHits"].as_u64().ok_or_else(|| fail("warmHits"))?,
        st["writes"].as_u64().ok_or_else(|| fail("writes"))?,
    ))
}

#[test]
fn live_mnemed_rejects_expired_revoked_overscoped_tampered_before_store_access() -> TestResult {
    let temp = tempfile::tempdir()?;
    let ws_root = temp.path().join("workspace");
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let ws = mneme_store::Workspace::create(&ws_root, config)?;
    let initial_rev = ws.current_revision()?;
    drop(ws);

    let session_path = temp.path().join("session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "sdk-tester",
            "workspace_root": ws_root,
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

    let root_key = iroh::SecretKey::from_bytes(&[7_u8; 32]);
    let agent_key = iroh::SecretKey::from_bytes(&[8_u8; 32]);
    let sub_key = iroh::SecretKey::from_bytes(&[9_u8; 32]);
    let now_secs =
        mneme_sync::timestamp_to_epoch_secs(mneme_store::Clock::now(&mneme_store::SystemClock))?;

    let scope_alpha = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "alpha")?;
    let scope_beta = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "beta")?;

    let write_token = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: agent_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([scope_alpha.clone(), scope_beta])?,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 2,
        },
    )?;

    let read_alpha = write_token.delegate(
        &agent_key,
        mneme_sync::DelegateRequest {
            subject: sub_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([scope_alpha.clone()])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: now_secs.saturating_sub(30),
            expires_at_secs: now_secs.saturating_add(1800),
            remaining_depth: Some(1),
        },
    )?;

    let expired_token = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: agent_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([scope_alpha.clone()])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: now_secs.saturating_sub(7200),
            expires_at_secs: now_secs.saturating_sub(3600),
            max_delegation_depth: 0,
        },
    )?;

    let mut tampered_token = read_alpha.clone();
    tampered_token.links[1].expires_at_secs = now_secs.saturating_add(3599);

    let b64_write = base64url_encode(&serde_json::to_vec(&write_token)?);
    let b64_read_alpha = base64url_encode(&serde_json::to_vec(&read_alpha)?);
    let b64_expired = base64url_encode(&serde_json::to_vec(&expired_token)?);
    let b64_tampered = base64url_encode(&serde_json::to_vec(&tampered_token)?);

    let daemon = spawn_daemon(
        &session_path,
        &socket,
        &root_key.public().to_string(),
        &rev_path,
    )?;

    let compile_alpha = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "mneme_compile_context",
            "arguments": {
                "contract_version": 1,
                "request_id": "ctx-alpha",
                "scope": ALPHA,
                "task": "check isolation",
                "as_of": AT
            }
        }
    });
    let compile_beta = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "mneme_compile_context",
            "arguments": {
                "contract_version": 1,
                "request_id": "ctx-beta",
                "scope": BETA,
                "task": "check isolation",
                "as_of": AT
            }
        }
    });

    // 1. Missing token -> HTTP 403 before store access.
    let (status, _) = http_post_mcp(&daemon.http, &daemon.token, None, &compile_alpha)?;
    assert_eq!(status, 403);

    // 2. Expired token -> HTTP 403 before MCP dispatch or store access.
    let (status, _) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_expired),
        &compile_alpha,
    )?;
    assert_eq!(status, 403);

    // 3. Tampered token -> HTTP 403 before MCP dispatch or store access.
    let (status, _) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_tampered),
        &compile_alpha,
    )?;
    assert_eq!(status, 403);

    // 4. Over-scoped token (read_alpha attempting BETA) -> denied before store access.
    let (status, body) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_read_alpha),
        &compile_beta,
    )?;
    assert_eq!(status, 200);
    let resp: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(resp["result"]["isError"], true);

    // 5. Under-authorized ReadOnly token attempting record write -> denied before store write.
    let ts = mneme_core::Timestamp::from_nanos(FIXED_NANOS);
    let ep_env = mneme_core::RecordEnvelope {
        schema_version: 1,
        kind: mneme_core::RecordKind::Episode,
        record_id: id_record(0x91),
        revision_id: id_rev(0x92),
        predecessor: None,
        scope: scope_alpha,
        recorded: mneme_core::RecordedTime::new(ts, 0),
        payload: mneme_core::Payload::new([
            (sym("actor"), mneme_core::Value::string("sdk-tester")),
            (
                sym("episode-type"),
                mneme_core::Value::symbol("verification"),
            ),
            (
                sym("occurred"),
                mneme_core::ValidTime::instant(ts).to_value(),
            ),
            (
                sym("summary"),
                mneme_core::Value::string("verified sdk write"),
            ),
        ]),
    };
    let record_doc = mneme_core::encode_document(&command_doc(
        "rec-1",
        "record",
        mneme_core::Value::symbol_dictionary([
            (
                sym("scope"),
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "alpha")?.to_value(),
            ),
            (sym("base-revision"), initial_rev.to_value()),
            (
                sym("idempotency-key"),
                mneme_core::Value::string("live-cap-write"),
            ),
            (
                sym("records"),
                mneme_core::Value::sequence(vec![ep_env.to_value()]),
            ),
        ]),
    ));
    let write_rpc = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "mneme_command",
            "arguments": { "document": record_doc }
        }
    });
    let (status, body) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_read_alpha),
        &write_rpc,
    )?;
    assert_eq!(status, 200);
    let resp: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(resp["result"]["isError"], true);

    // Prove ZERO store reads and ZERO store writes happened across all 5 rejected calls!
    let (cold, warm, writes) = daemon_counters(&daemon.socket)?;
    assert_eq!(cold, 0);
    assert_eq!(warm, 0);
    assert_eq!(writes, 0);

    // 6. Valid SyncPush token succeeds on record write.
    let (status, body) = http_post_mcp(&daemon.http, &daemon.token, Some(&b64_write), &write_rpc)?;
    assert_eq!(status, 200);
    let resp: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(resp["result"]["isError"], false);
    let (_, _, writes_after) = daemon_counters(&daemon.socket)?;
    assert_eq!(writes_after, 1);

    // 7. Valid attenuated ReadOnly token succeeds on mneme_compile_context (both HTTP & Unix).
    let (status, body) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_read_alpha),
        &compile_alpha,
    )?;
    assert_eq!(status, 200);
    let resp: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(resp["result"]["isError"], false);
    let packet_text = resp["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("missing packet text"))?;
    let packet: serde_json::Value = serde_json::from_str(packet_text)?;
    assert_eq!(packet["format"], "mneme.context-packet");
    assert_eq!(packet["scope"], ALPHA);

    let unix_ok = unix_call(
        &daemon.socket,
        &serde_json::json!({
            "v": 1,
            "op": "mcp",
            "scope": ALPHA,
            "capability": b64_read_alpha,
            "body": compile_alpha
        }),
    )?;
    assert_eq!(unix_ok["ok"], true);
    assert_eq!(unix_ok["body"]["result"]["isError"], false);

    // 8. Live revocation of the root token IMMEDIATELY blocks the attenuated child token!
    let mut rev_set = mneme_sync::RevocationSet::new();
    let tombstone = mneme_sync::RevocationTombstone::issue(
        &root_key,
        VAULT,
        write_token.root_id().ok_or_else(|| fail("root id"))?,
        now_secs,
        Some("session revoked"),
    )?;
    let _ = rev_set.insert(tombstone)?;
    rev_set.save(&rev_path)?;

    let (status, _) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_read_alpha),
        &compile_alpha,
    )?;
    assert_eq!(status, 403);

    // Revoked token is also rejected on non-tool MCP methods (tools/list) with HTTP 403.
    let tools_list = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/list",
        "params": {}
    });
    let (status, _) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        Some(&b64_read_alpha),
        &tools_list,
    )?;
    assert_eq!(status, 403);

    let unix_revoked = unix_call(
        &daemon.socket,
        &serde_json::json!({
            "v": 1,
            "op": "mcp",
            "scope": ALPHA,
            "capability": b64_read_alpha,
            "body": compile_alpha
        }),
    )?;
    assert_eq!(unix_revoked["ok"], false);
    Ok(())
}
