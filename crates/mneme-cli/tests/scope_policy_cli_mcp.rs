//! End-to-end integration tests for Wave 9:
//! 1. Rising-Tide unification of `mneme_recall` onto upstream `mneme_api::ApiCommand::Recall`
//!    with Wave 6/7 (`#63`) options (`temporal_constraint`, `lexical_version`,
//!    `query_budget_bytes`, `chunk_overlap_bytes`, `shard_search`).
//! 2. Wave 8 `#69` policy-tiered scope admission and explicit human cross-tier
//!    claim promotion across CLI (`mneme scope-policy`), stdio MCP (`mneme agent mcp`),
//!    and persistent daemon (`mnemed`).

use std::io::{Read as _, Write as _};

type TestError = Box<dyn std::error::Error + Send + Sync>;
type TestResult<T = ()> = Result<T, TestError>;

const WORKING_DEV: &str = "task:working:dev";
const AGENT_BOT: &str = "agent:bot";
const CANONICAL: &str = "project:canonical";
const SECRET: &str = "project:secret";
const VAULT: &str = "wave9-scope-policy-vault";

fn fail(message: impl Into<String>) -> TestError {
    std::io::Error::other(message.into()).into()
}

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

fn mnemed_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mnemed")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn scope(text: &str) -> TestResult<mneme_core::ScopeId> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| fail(format!("invalid scope {text}")))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| fail(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local).map_err(|msg| fail(msg.to_owned()))
}

fn ts(text: &str) -> TestResult<mneme_core::Timestamp> {
    mneme_core::Timestamp::parse(text).map_err(|msg| fail(msg.to_owned()))
}

fn open_ws(root: &std::path::Path) -> TestResult<mneme_store::Workspace> {
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    if root.exists() {
        Ok(mneme_store::Workspace::open(root, config)?)
    } else {
        Ok(mneme_store::Workspace::create(root, config)?)
    }
}

fn run_mneme(args: &[&str]) -> TestResult<std::process::Output> {
    Ok(std::process::Command::new(mneme_bin())
        .args(args)
        .output()?)
}

fn parse_json(bytes: &[u8]) -> TestResult<serde_json::Value> {
    Ok(serde_json::from_slice(bytes)?)
}

fn mcp_tool_call(id: u64, name: &str, arguments: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": arguments
        }
    })
}

fn tool_text_json(frame: &serde_json::Value) -> TestResult<serde_json::Value> {
    let text = frame["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail(format!("missing tool text in {frame}")))?;
    Ok(serde_json::from_str(text)?)
}

fn tagged_field<'a>(value: &'a mneme_core::Value, name: &str) -> TestResult<&'a mneme_core::Value> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .ok_or_else(|| fail(format!("missing tagged field {name:?}")))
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
        out.push(char::from(TABLE[((triple >> 18) & 0x3f) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3f) as usize]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((triple >> 6) & 0x3f) as usize]));
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[(triple & 0x3f) as usize]));
        }
    }
    out
}

struct DaemonChild {
    child: std::process::Child,
    http: std::net::SocketAddr,
    token: String,
}

impl Drop for DaemonChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_daemon(
    session_path: &std::path::Path,
    socket: &std::path::Path,
    http_scopes: &[&str],
    cap_root: &str,
    revocations: &std::path::Path,
) -> TestResult<DaemonChild> {
    let mut cmd = std::process::Command::new(mnemed_bin());
    cmd.args([
        "serve",
        "--session",
        session_path.to_str().ok_or_else(|| fail("session utf8"))?,
        "--socket",
        socket.to_str().ok_or_else(|| fail("socket utf8"))?,
        "--http",
        "127.0.0.1:0",
    ]);
    for http_scope in http_scopes {
        cmd.args(["--http-scope", http_scope]);
    }
    let mut child = cmd
        .args([
            "--capability-root",
            cap_root,
            "--capability-vault",
            VAULT,
            "--revocations",
            revocations.to_str().ok_or_else(|| fail("rev utf8"))?,
            "--require-capability",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| fail("mnemed stdout unavailable"))?;
    let mut reader = std::io::BufReader::new(stdout);
    let mut line = String::new();
    std::io::BufRead::read_line(&mut reader, &mut line)?;
    let ready: serde_json::Value = serde_json::from_str(line.trim()).map_err(|err| {
        let mut stderr = String::new();
        if let Some(mut s) = child.stderr.take() {
            let _ = s.read_to_string(&mut stderr);
        }
        fail(format!(
            "mnemed did not emit ready JSON ({err}): stdout={line:?} stderr={stderr:?}"
        ))
    })?;
    let http_str = ready["http"]
        .as_str()
        .ok_or_else(|| fail(format!("missing http in {ready}")))?;
    let http: std::net::SocketAddr = http_str.parse()?;
    let token_file = ready["tokenFile"]
        .as_str()
        .ok_or_else(|| fail(format!("missing tokenFile in {ready}")))?;
    let token = std::fs::read_to_string(token_file)?.trim().to_owned();
    Ok(DaemonChild { child, http, token })
}

fn http_post_mcp(
    addr: &std::net::SocketAddr,
    bearer: &str,
    capability: &str,
    body: &serde_json::Value,
) -> TestResult<(u16, serde_json::Value)> {
    let payload = serde_json::to_vec(body)?;
    let mut stream = std::net::TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(15)))?;
    let req = format!(
        "POST /mcp HTTP/1.1\r\n\
         Host: {addr}\r\n\
         Authorization: Bearer {bearer}\r\n\
         X-Mneme-Capability: {capability}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(req.as_bytes())?;
    stream.write_all(&payload)?;
    stream.flush()?;

    let mut response = Vec::new();
    stream.read_to_end(&mut response)?;
    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| fail("malformed HTTP response"))?;
    let header_text = std::str::from_utf8(&response[..split])?;
    let status: u16 = header_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or_else(|| fail("missing HTTP status"))?
        .parse()?;
    let json: serde_json::Value = serde_json::from_slice(&response[split + 4..])?;
    Ok((status, json))
}

fn seed_entity_and_source(
    ws: &mut mneme_store::Workspace,
    scope_id: &mneme_core::ScopeId,
    entity_byte: u8,
    source_byte: u8,
    source_bytes: &[u8],
    key: &str,
) -> TestResult<(mneme_core::RecordId, mneme_core::RecordId)> {
    let entity_id = rid(entity_byte);
    let source_id = rid(source_byte);
    let entity = mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: rev(entity_byte),
        predecessor: None,
        scope: scope_id.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("project"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(format!("Entity-{entity_byte:02x}")),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    };
    let path_hint = format!("seed-{source_byte:02x}.txt");
    let (source, blob) = mneme_memory::build_source(
        source_id,
        rev(source_byte),
        scope_id,
        mneme_memory::SourceOptions {
            bytes: source_bytes,
            media_type: "text/plain",
            entity: Some(entity_id),
            path_hint: Some(&path_hint),
        },
    )?;
    let mut engine = mneme_memory::Engine::new(ws, mneme_memory::Access::Operator);
    engine.commit(mneme_memory::Batch {
        actor: "seed-author".to_owned(),
        scope: scope_id.clone(),
        idempotency_key: key.to_owned(),
        records: vec![entity, source],
        source_blobs: vec![blob],
        publications: Vec::new(),
    })?;
    Ok((entity_id, source_id))
}

struct SeedAssertionSpec<'a> {
    scope: &'a mneme_core::ScopeId,
    subject: mneme_core::RecordId,
    source_id: mneme_core::RecordId,
    source_rev: mneme_core::RevisionId,
    evidence_byte: u8,
    assertion_byte: u8,
    predicate: &'a str,
    value: &'a str,
    valid_time: mneme_core::ValidTime,
    deterministic_extractor: Option<&'a str>,
    accept_with: Option<(u8, u8)>,
    key: &'a str,
}

fn seed_assertion(
    ws: &mut mneme_store::Workspace,
    spec: &SeedAssertionSpec<'_>,
) -> TestResult<mneme_core::RecordId> {
    let evidence_id = rid(spec.evidence_byte);
    let assertion_id = rid(spec.assertion_byte);
    let mut assertion = mneme_memory::build_proposed_assertion(
        assertion_id,
        rev(spec.assertion_byte),
        spec.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: spec.subject,
            predicate: spec.predicate,
            value: mneme_core::Value::string(spec.value),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: "seed-author",
            valid_time: spec.valid_time,
            evidence: &[mneme_core::Reference::local(
                evidence_id,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    if let Some(extractor) = spec.deterministic_extractor {
        mneme_memory::attach_deterministic_extractor(&mut assertion, extractor)?;
    }
    let evidence = mneme_memory::build_evidence(
        evidence_id,
        rev(spec.evidence_byte),
        spec.scope,
        mneme_memory::EvidenceOptions {
            assertion: assertion_id,
            source: spec.source_id,
            source_revision: spec.source_rev,
            span: None,
            anchor: Some(spec.predicate),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let mut engine = mneme_memory::Engine::new(ws, mneme_memory::Access::Operator);
    engine.commit(mneme_memory::Batch {
        actor: "seed-author".to_owned(),
        scope: spec.scope.clone(),
        idempotency_key: spec.key.to_owned(),
        records: vec![assertion, evidence],
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })?;
    if let Some((dec_byte, acc_rev_byte)) = spec.accept_with {
        let base = ws.current_revision()?;
        let latest = ws
            .current_record(assertion_id)?
            .ok_or_else(|| fail("missing seeded assertion"))?;
        let dec = mneme_memory::build_decision(
            rid(dec_byte),
            rev(dec_byte),
            spec.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: assertion_id,
                actor: "seed-author",
                policy: "test-policy/v1",
                input_revision: base,
                outcome: "accepted",
                rationale: "seed accepted belief",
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
        let mut eng = mneme_memory::Engine::new(ws, mneme_memory::Access::Operator);
        eng.commit(mneme_memory::Batch {
            actor: "seed-author".to_owned(),
            scope: spec.scope.clone(),
            idempotency_key: format!("{}-accept", spec.key),
            records: vec![dec, accepted],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })?;
    }
    Ok(assertion_id)
}

#[test]
fn unified_recall_api_supports_wave6_and_wave7_options_on_cli_stdio_and_daemon() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let canonical = scope(CANONICAL)?;

    {
        let mut ws = open_ws(&root)?;
        let long_source = format!(
            "aurora_telemetry_report_january {} quantum_shard_checkpoint_alpha.",
            "distributed vector quantization rescoring pipeline ".repeat(12)
        );
        let (subject, source_id) = seed_entity_and_source(
            &mut ws,
            &canonical,
            0x10,
            0x11,
            long_source.as_bytes(),
            "seed-w9-recall-base",
        )?;
        seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &canonical,
                subject,
                source_id,
                source_rev: rev(0x11),
                evidence_byte: 0x20,
                assertion_byte: 0x21,
                predicate: "release_note",
                value: "aurora_january_shard_v7",
                valid_time: mneme_core::ValidTime::between(
                    ts("2026-01-05T00:00:00Z")?,
                    ts("2026-01-25T00:00:00Z")?,
                )?,
                deterministic_extractor: None,
                accept_with: Some((0x22, 0x23)),
                key: "seed-jan-shard-claim",
            },
        )?;
        seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &canonical,
                subject,
                source_id,
                source_rev: rev(0x11),
                evidence_byte: 0x24,
                assertion_byte: 0x25,
                predicate: "release_note",
                value: "aurora_august_shard_v8",
                valid_time: mneme_core::ValidTime::between(
                    ts("2026-08-05T00:00:00Z")?,
                    ts("2026-08-25T00:00:00Z")?,
                )?,
                deterministic_extractor: None,
                accept_with: Some((0x26, 0x27)),
                key: "seed-aug-shard-claim",
            },
        )?;
    }

    // 1. CLI `mneme memory recall` routed through `mneme-api` with Wave 6 + Wave 7 (#63) flags.
    let root_str = root.to_str().ok_or_else(|| fail("root utf8"))?;
    let cli_ok = run_mneme(&[
        "memory",
        "recall",
        root_str,
        "--scope",
        CANONICAL,
        "--query",
        "aurora shard",
        "--at",
        "2026-09-01T00:00:00Z",
        "--temporal",
        "historical",
        "--lexical-version",
        "bm25f-v3",
        "--language-hint",
        "en",
        "--valid-between",
        "2026-01-01T00:00:00Z..2026-01-31T23:59:59Z",
        "--query-budget-bytes",
        "1024",
        "--chunk-overlap-bytes",
        "64",
        "--shard-quantization",
        "binary-prefilter-int8",
        "--shard-rescore-top-m",
        "16",
        "--shard-binary-prefilter-candidates",
        "32",
        "--json",
    ])?;
    assert!(
        cli_ok.status.success(),
        "cli recall failed: {}",
        String::from_utf8_lossy(&cli_ok.stderr)
    );
    let cli_json = parse_json(&cli_ok.stdout)?;
    assert_eq!(cli_json["lexicalVersion"], "bm25f-v3");
    assert_eq!(cli_json["languageHint"], "en");
    assert_eq!(cli_json["queryBudget"]["budgetBytes"], 1024);
    assert_eq!(cli_json["temporalPlan"]["isHardFilter"], true);
    let cli_texts: String = cli_json["candidates"]
        .as_array()
        .ok_or_else(|| fail("candidates"))?
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(cli_texts.contains("aurora_january_shard_v7"));
    assert!(!cli_texts.contains("aurora_august_shard_v8"));

    // Fail-closed validation on CLI `--chunk-overlap-bytes 4097` (> MAX 4096).
    let cli_bad_overlap = run_mneme(&[
        "memory",
        "recall",
        root_str,
        "--scope",
        CANONICAL,
        "--query",
        "aurora",
        "--chunk-overlap-bytes",
        "4097",
    ])?;
    assert!(!cli_bad_overlap.status.success());

    // 2. Stdio MCP (`mneme agent mcp`) with a deterministic local semantic worker
    //    verifying `shard`, `temporal-plan`, and `query-budget` diagnostics flow
    //    directly from upstream `mneme-api::ApiService`!
    let worker_script = temp.path().join("mock-embed-worker.mjs");
    std::fs::write(
        &worker_script,
        r#"import fs from 'node:fs';
const req = JSON.parse(fs.readFileSync(0, 'utf8'));
const dim = 768;
const data = req.input.map((text, index) => {
  const vec = new Array(dim).fill(0);
  for (let i = 0; i < text.length; i++) {
    vec[i % dim] += (text.charCodeAt(i) % 31) / 31;
  }
  const norm = Math.hypot(...vec) || 1;
  return { index, embedding: vec.map((v) => v / norm) };
});
process.stdout.write(JSON.stringify({ model: req.model, data }));
"#,
    )?;
    let node_bin = std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|dir| dir.join("node"))
                .find(|candidate| candidate.is_file())
        })
        .and_then(|path| path.to_str().map(str::to_owned))
        .ok_or_else(|| fail("node binary not found in PATH"))?;
    let semantic_config = temp.path().join("semantic-config.json");
    std::fs::write(
        &semantic_config,
        serde_json::to_string_pretty(&serde_json::json!({
            "model": {
                "adapter_id": "wave9-mock-embed",
                "adapter_version": "1",
                "model_id": "wave9-test-embed-768",
                "model_revision": "r1",
                "artifact_digest": format!("sha256:{}", "a".repeat(64)),
                "tokenizer_id": "wave9-tokenizer",
                "tokenizer_digest": format!("sha256:{}", "b".repeat(64))
            },
            "worker": {
                "executable": node_bin,
                "args": [worker_script]
            },
            "limits": {
                "max_input_bytes": 131_072,
                "max_output_bytes": 2_097_152,
                "max_wall_time_ms": 10_000
            },
            "settings": "nomic-embed-text-v1.5"
        }))?,
    )?;
    let session_path = temp.path().join("stdio-session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "wave9-mcp-agent",
            "workspace_root": root,
            "scopes": [CANONICAL]
        }))?,
    )?;

    let stdio_reqs = [
        mcp_tool_call(
            1,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "w9-stdio-shard-recall",
                "scope": CANONICAL,
                "query": "aurora january shard",
                "at": "2026-09-01T00:00:00Z",
                "temporal": "historical",
                "modes": ["lexical", "semantic"],
                "lexical_version": "bm25f-v3",
                "language_hint": "en",
                "query_budget_bytes": "1024",
                "temporal_constraint": {
                    "valid_between": ["2026-01-01T00:00:00Z", "2026-01-31T23:59:59Z"]
                },
                "chunk_overlap_bytes": 64,
                "shard_search": {
                    "quantization": "binary-prefilter-int8",
                    "rescore_top_m": 8,
                    "binary_prefilter_candidates": 16
                }
            }),
        ),
        mcp_tool_call(
            2,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "w9-stdio-bad-overlap",
                "scope": CANONICAL,
                "query": "aurora",
                "at": "2026-09-01T00:00:00Z",
                "chunk_overlap_bytes": 5000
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
            "--semantic-config",
            semantic_config
                .to_str()
                .ok_or_else(|| fail("semantic config utf8"))?,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().ok_or_else(|| fail("stdin"))?;
        for req in &stdio_reqs {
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
    assert_eq!(lines.len(), stdio_reqs.len());

    // First call: verify `shard`, `temporal-plan`, and `query-budget` flow directly from `mneme-api`!
    assert_eq!(lines[0]["result"]["isError"], false, "{}", lines[0]);
    let recall_text = lines[0]["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("recall text"))?;
    let decoded = mneme_core::decode_document(recall_text)?;
    let data = tagged_field(&decoded, "data")?;
    assert_eq!(
        tagged_field(data, "lexical-version")?.as_string(),
        Some("bm25f-v3")
    );
    assert_eq!(
        tagged_field(tagged_field(data, "temporal-plan")?, "is-hard-filter")?,
        &mneme_core::Value::Boolean(true)
    );
    assert_eq!(
        tagged_field(tagged_field(data, "query-budget")?, "budget-bytes")?
            .as_integer()
            .and_then(mneme_core::SignedInteger::to_i64),
        Some(1024)
    );
    let shard = tagged_field(data, "shard")?;
    assert_eq!(
        tagged_field(shard, "quantization")?
            .as_symbol()
            .map(mneme_core::Symbol::as_str),
        Some("binary-prefilter-int8")
    );
    assert_eq!(
        tagged_field(shard, "rescore-top-m")?
            .as_integer()
            .and_then(mneme_core::SignedInteger::to_i64),
        Some(8)
    );
    assert!(
        tagged_field(shard, "scope-shards-touched")?
            .as_integer()
            .and_then(mneme_core::SignedInteger::to_i64)
            .unwrap_or(0)
            >= 1
    );

    // Second call: chunk_overlap_bytes > 4096 refused fail-closed.
    assert_eq!(lines[1]["result"]["isError"], true, "{}", lines[1]);

    // 3. Persistent `mnemed` daemon HTTP MCP routed through unified `mneme-api` path.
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
    let root_key = iroh::SecretKey::from_bytes(&[41_u8; 32]);
    let read_key = iroh::SecretKey::from_bytes(&[42_u8; 32]);
    let now_secs =
        mneme_sync::timestamp_to_epoch_secs(mneme_store::Clock::now(&mneme_store::SystemClock))?;
    let read_cap = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: read_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([canonical])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;
    let b64_read = base64url_encode(&serde_json::to_vec(&read_cap)?);
    let daemon = spawn_daemon(
        &session_path,
        &socket,
        &[CANONICAL],
        &root_key.public().to_string(),
        &rev_path,
    )?;

    let (status, listed) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_read,
        &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )?;
    assert_eq!(status, 200);
    let recall_schema = listed["result"]["tools"]
        .as_array()
        .ok_or_else(|| fail("tools"))?
        .iter()
        .find(|t| t["name"] == "mneme_recall")
        .ok_or_else(|| fail("mneme_recall schema"))?;
    assert!(recall_schema["inputSchema"]["properties"]["chunk_overlap_bytes"].is_object());
    assert!(recall_schema["inputSchema"]["properties"]["shard_search"].is_object());

    let (status, daemon_recall) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_read,
        &mcp_tool_call(
            2,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "w9-daemon-recall",
                "scope": CANONICAL,
                "query": "aurora shard",
                "at": "2026-09-01T00:00:00Z",
                "temporal": "historical",
                "lexical_version": "bm25f-v3",
                "temporal_constraint": {
                    "valid_between": ["2026-08-01T00:00:00Z", "2026-08-31T23:59:59Z"]
                },
                "chunk_overlap_bytes": 128,
                "shard_search": {
                    "quantization": "int8",
                    "rescore_top_m": 16
                }
            }),
        ),
    )?;
    assert_eq!(status, 200);
    assert_eq!(daemon_recall["result"]["isError"], false, "{daemon_recall}");
    let daemon_doc = mneme_core::decode_document(
        daemon_recall["result"]["content"][0]["text"]
            .as_str()
            .ok_or_else(|| fail("daemon recall text"))?,
    )?;
    let daemon_data = tagged_field(&daemon_doc, "data")?;
    assert_eq!(
        tagged_field(daemon_data, "lexical-version")?.as_string(),
        Some("bm25f-v3")
    );
    assert_eq!(
        tagged_field(
            tagged_field(daemon_data, "temporal-plan")?,
            "is-hard-filter"
        )?,
        &mneme_core::Value::Boolean(true)
    );
    let daemon_texts: String = tagged_field(daemon_data, "candidates")?
        .as_sequence()
        .ok_or_else(|| fail("daemon candidates"))?
        .iter()
        .filter_map(|item| {
            item.as_dictionary()
                .and_then(|d| d.get(&mneme_core::Value::symbol("text")))
                .and_then(mneme_core::Value::as_string)
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(daemon_texts.contains("aurora_august_shard_v8"));
    assert!(!daemon_texts.contains("aurora_january_shard_v7"));

    // Daemon fails closed on over-cap `chunk_overlap_bytes`.
    let (_, daemon_bad) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_read,
        &mcp_tool_call(
            3,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "w9-daemon-bad",
                "scope": CANONICAL,
                "query": "aurora",
                "at": "2026-09-01T00:00:00Z",
                "chunk_overlap_bytes": 9999
            }),
        ),
    )?;
    assert_eq!(daemon_bad["result"]["isError"], true);

    Ok(())
}

#[test]
fn cli_scope_policy_tier_admit_and_promote_enforce_kernel_invariants() -> TestResult {
    // 1. Deterministic `mneme scope-policy tier` classification across raw & canonical scopes.
    for (input_scope, expected_tier, expected_eligible) in [
        ("working:dev", "working-agent", true),
        ("agent:bot", "working-agent", true),
        ("task:working:dev", "working-agent", true),
        ("workspace:working:dev", "working-agent", true),
        ("canonical", "human-gated", false),
        ("project:x", "human-gated", false),
        ("project:canonical", "human-gated", false),
    ] {
        let out = run_mneme(&["scope-policy", "tier", "--scope", input_scope, "--json"])?;
        assert!(
            out.status.success(),
            "tier failed for {input_scope}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let body = parse_json(&out.stdout)?;
        assert_eq!(body["scope"], input_scope);
        assert_eq!(body["tier"], expected_tier);
        assert_eq!(body["policyAdmissionEligible"], expected_eligible);
        assert_eq!(body["humanGatedOnlyDefault"], true);
    }

    // 2. Seed workspace with `task:working:dev` and `project:canonical` assertions.
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let root_s = root.to_str().ok_or_else(|| fail("root utf8"))?;
    let working = scope(WORKING_DEV)?;
    let canonical = scope(CANONICAL)?;

    let (
        working_clean_assertion,
        working_conflicted_assertion,
        working_erased_assertion,
        canonical_assertion,
    ) = {
        let mut ws = open_ws(&root)?;
        let (work_subj, work_src) = seed_entity_and_source(
            &mut ws,
            &working,
            0x30,
            0x31,
            b"verified deterministic build telemetry for working scope",
            "seed-working-base",
        )?;
        let (_, erase_src) = seed_entity_and_source(
            &mut ws,
            &working,
            0x32,
            0x33,
            b"ephemeral secret log destined for retention erasure",
            "seed-working-erase-src",
        )?;
        let (canon_subj, canon_src) = seed_entity_and_source(
            &mut ws,
            &canonical,
            0x34,
            0x35,
            b"canonical production architecture specification",
            "seed-canonical-base",
        )?;

        // Clean proposed assertion in `task:working:dev` backed by deterministic extractor.
        let clean_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &working,
                subject: work_subj,
                source_id: work_src,
                source_rev: rev(0x31),
                evidence_byte: 0x40,
                assertion_byte: 0x41,
                predicate: "build_target",
                value: "x86_64-linux-musl",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("cargo-metadata-extractor/v1"),
                accept_with: None,
                key: "seed-working-clean",
            },
        )?;

        // Existing accepted assertion on `(work_subj, "deploy_channel") = "stable"`
        // plus a conflicting proposed assertion `"canary"` on the same slot!
        let _stable_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &working,
                subject: work_subj,
                source_id: work_src,
                source_rev: rev(0x31),
                evidence_byte: 0x42,
                assertion_byte: 0x43,
                predicate: "deploy_channel",
                value: "stable",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: None,
                accept_with: Some((0x44, 0x45)),
                key: "seed-working-stable",
            },
        )?;
        let conflict_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &working,
                subject: work_subj,
                source_id: work_src,
                source_rev: rev(0x31),
                evidence_byte: 0x46,
                assertion_byte: 0x47,
                predicate: "deploy_channel",
                value: "canary",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("cargo-metadata-extractor/v1"),
                accept_with: None,
                key: "seed-working-conflict",
            },
        )?;

        // Proposed assertion in `task:working:dev` whose source will be forgotten.
        let erased_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &working,
                subject: work_subj,
                source_id: erase_src,
                source_rev: rev(0x33),
                evidence_byte: 0x48,
                assertion_byte: 0x49,
                predicate: "secret_token_hint",
                value: "ephemeral-dirty-value",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("cargo-metadata-extractor/v1"),
                accept_with: None,
                key: "seed-working-erased",
            },
        )?;

        // Forget `erase_src` so `erased_id` has erasure-dirty transitive ancestry!
        let base_rev = ws.current_revision()?;
        let mut retention = mneme_retention::Engine::new(&mut ws);
        retention.execute(mneme_retention::Request {
            actor: "retention-officer".to_owned(),
            scope: working.clone(),
            base_revision: base_rev,
            idempotency_key: "forget-erase-src".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(erase_src),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })?;

        // Proposed assertion in `project:canonical` (HumanGated).
        let canon_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &canonical,
                subject: canon_subj,
                source_id: canon_src,
                source_rev: rev(0x35),
                evidence_byte: 0x4a,
                assertion_byte: 0x4b,
                predicate: "canon_rule",
                value: "must-stay-human-gated",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("cargo-metadata-extractor/v1"),
                accept_with: None,
                key: "seed-canonical-proposed",
            },
        )?;

        (clean_id, conflict_id, erased_id, canon_id)
    };

    // 3. `admit` SUCCEEDS on `task:working:dev` under opt-in policy with verified deterministic extractor!
    let admit_ok = run_mneme(&[
        "scope-policy",
        "admit",
        "--workspace",
        root_s,
        "--scope",
        WORKING_DEV,
        "--assertion",
        &working_clean_assertion.to_hex(),
        "--policy-version",
        "1",
        "--allow-deterministic-extractor",
        "--actor",
        "policy-bot",
        "--json",
    ])?;
    assert!(
        admit_ok.status.success(),
        "working admit failed: {}",
        String::from_utf8_lossy(&admit_ok.stderr)
    );
    let admit_body = parse_json(&admit_ok.stdout)?;
    assert_eq!(admit_body["tier"], "working-agent");
    assert_eq!(admit_body["outcome"], "admit-by-policy");
    assert_eq!(admit_body["admitted"], true);
    assert_eq!(admit_body["policyVersion"], 1);
    assert_eq!(
        admit_body["matchedCriteria"],
        serde_json::json!(["deterministic-extractor"])
    );
    assert!(admit_body["decisionId"].is_string());

    // 4. `admit` FAILS CLOSED on `project:canonical` (HumanGated)!
    let admit_canon = run_mneme(&[
        "scope-policy",
        "admit",
        "--workspace",
        root_s,
        "--scope",
        CANONICAL,
        "--assertion",
        &canonical_assertion.to_hex(),
        "--policy-version",
        "1",
        "--allow-deterministic-extractor",
        "--json",
    ])?;
    assert!(
        !admit_canon.status.success(),
        "canonical policy admission must fail closed"
    );

    // 5. `admit` FAILS CLOSED on conflicted assertion (leaves assertion Proposed, exit code 1)!
    let admit_conflict = run_mneme(&[
        "scope-policy",
        "admit",
        "--workspace",
        root_s,
        "--scope",
        WORKING_DEV,
        "--assertion",
        &working_conflicted_assertion.to_hex(),
        "--policy-version",
        "1",
        "--allow-deterministic-extractor",
        "--json",
    ])?;
    assert!(
        !admit_conflict.status.success(),
        "conflicted assertion must require human review"
    );
    let conflict_body = parse_json(&admit_conflict.stdout)?;
    assert_eq!(conflict_body["outcome"], "require-human-review");
    assert_eq!(conflict_body["admitted"], false);
    assert_eq!(conflict_body["evidence"]["isConflicted"], true);

    // 6. `admit` FAILS CLOSED on erasure-dirty assertion!
    let admit_erased = run_mneme(&[
        "scope-policy",
        "admit",
        "--workspace",
        root_s,
        "--scope",
        WORKING_DEV,
        "--assertion",
        &working_erased_assertion.to_hex(),
        "--policy-version",
        "1",
        "--allow-deterministic-extractor",
        "--json",
    ])?;
    assert!(
        !admit_erased.status.success(),
        "erasure-dirty assertion must fail closed"
    );

    // 7. `promote` SUCCEEDS promoting eligible `task:working:dev` assertion into `project:canonical`
    //    with explicit human actor & rationale!
    let promote_ok = run_mneme(&[
        "scope-policy",
        "promote",
        "--workspace",
        root_s,
        "--source-scope",
        WORKING_DEV,
        "--target-scope",
        CANONICAL,
        "--assertion",
        &working_clean_assertion.to_hex(),
        "--actor",
        "human-reviewer",
        "--rationale",
        "verified release build target for canonical scope",
        "--policy",
        "release-governance/v1",
        "--json",
    ])?;
    assert!(
        promote_ok.status.success(),
        "promote failed: {}",
        String::from_utf8_lossy(&promote_ok.stderr)
    );
    let promoted = parse_json(&promote_ok.stdout)?;
    assert_eq!(promoted["sourceScope"], WORKING_DEV);
    assert_eq!(promoted["sourceTier"], "working-agent");
    assert_eq!(promoted["targetScope"], CANONICAL);
    assert_eq!(promoted["targetTier"], "human-gated");
    assert_eq!(promoted["actor"], "human-reviewer");
    let target_assertion_hex = promoted["targetAssertionId"]
        .as_str()
        .ok_or_else(|| fail("targetAssertionId"))?;
    let target_assertion_id = mneme_core::RecordId::from_hex(target_assertion_hex)?;

    // Verify target assertion is committed and Accepted in `project:canonical`.
    {
        let mut ws = open_ws(&root)?;
        let engine = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator);
        let view = engine.view()?;
        let target_view = view.assertion(target_assertion_id)?;
        assert_eq!(target_view.record.scope, canonical);
        assert_eq!(target_view.lifecycle, mneme_core::Lifecycle::Accepted);
    }

    // 8. `promote` REFUSES promoting an assertion with erased transitive ancestry!
    let promote_erased = run_mneme(&[
        "scope-policy",
        "promote",
        "--workspace",
        root_s,
        "--source-scope",
        WORKING_DEV,
        "--target-scope",
        CANONICAL,
        "--assertion",
        &working_erased_assertion.to_hex(),
        "--actor",
        "human-reviewer",
        "--rationale",
        "should be refused over erased ancestry",
        "--json",
    ])?;
    assert!(
        !promote_erased.status.success(),
        "promotion over erased transitive ancestry must fail closed"
    );

    Ok(())
}

#[test]
fn mcp_scope_policy_tools_on_agent_stdio_and_mnemed_enforce_auth_and_erasure() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("vault");
    let working = scope(WORKING_DEV)?;
    let agent = scope(AGENT_BOT)?;
    let canonical = scope(CANONICAL)?;

    let (agent_clean_assertion, agent_erased_assertion) = {
        let mut ws = open_ws(&root)?;
        let (subj, clean_src) = seed_entity_and_source(
            &mut ws,
            &agent,
            0x60,
            0x61,
            b"verified agent benchmark note for mcp cross-tier promotion",
            "seed-agent-clean-src",
        )?;
        let (_, erase_src) = seed_entity_and_source(
            &mut ws,
            &agent,
            0x62,
            0x63,
            b"sensitive agent scratchpad to be forgotten",
            "seed-agent-erase-src",
        )?;
        let clean_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &agent,
                subject: subj,
                source_id: clean_src,
                source_rev: rev(0x61),
                evidence_byte: 0x64,
                assertion_byte: 0x65,
                predicate: "benchmark_winner",
                value: "quantized_int8_shard_milestone_zeta",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("bench-extractor/v1"),
                accept_with: None,
                key: "seed-agent-clean-claim",
            },
        )?;
        let erased_id = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &agent,
                subject: subj,
                source_id: erase_src,
                source_rev: rev(0x63),
                evidence_byte: 0x66,
                assertion_byte: 0x67,
                predicate: "benchmark_secret",
                value: "erased_scratchpad_secret",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("bench-extractor/v1"),
                accept_with: None,
                key: "seed-agent-erased-claim",
            },
        )?;
        // Also seed a clean assertion in `task:working:dev` for stdio MCP promotion.
        let (w_subj, w_src) = seed_entity_and_source(
            &mut ws,
            &working,
            0x68,
            0x69,
            b"stdio working scope verified result",
            "seed-stdio-work-src",
        )?;
        let _stdio_claim = seed_assertion(
            &mut ws,
            &SeedAssertionSpec {
                scope: &working,
                subject: w_subj,
                source_id: w_src,
                source_rev: rev(0x69),
                evidence_byte: 0x6a,
                assertion_byte: 0x6b,
                predicate: "stdio_result",
                value: "stdio_promoted_fact_v9",
                valid_time: mneme_core::ValidTime::always(),
                deterministic_extractor: Some("stdio-extractor/v1"),
                accept_with: None,
                key: "seed-stdio-work-claim",
            },
        )?;

        // Forget `erase_src` so `erased_id` has erased transitive ancestry.
        let base_rev = ws.current_revision()?;
        let mut retention = mneme_retention::Engine::new(&mut ws);
        retention.execute(mneme_retention::Request {
            actor: "retention-officer".to_owned(),
            scope: agent.clone(),
            base_revision: base_rev,
            idempotency_key: "forget-agent-erase-src".to_owned(),
            operation: mneme_retention::OperationKind::Forget,
            selector: mneme_retention::Selector::Source(erase_src),
            effective: None,
            policy: mneme_retention::Policy {
                version: mneme_retention::POLICY_VERSION.to_owned(),
                retain_assertion_after_prune: true,
                block_content_replay: true,
                retain_withdrawn_evidence_metadata: true,
            },
        })?;
        (clean_id, erased_id)
    };
    let stdio_work_assertion = rid(0x6b);

    // 1. Test stdio MCP (`mneme agent mcp`) with session granting `task:working:dev` + `project:canonical`.
    let stdio_session = temp.path().join("stdio-policy-session.json");
    std::fs::write(
        &stdio_session,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "human-stdio-reviewer",
            "workspace_root": root,
            "scopes": [WORKING_DEV, CANONICAL]
        }))?,
    )?;

    let stdio_reqs = [
        mcp_tool_call(
            1,
            "mneme_scope_tier",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-tier-work",
                "scope": WORKING_DEV
            }),
        ),
        mcp_tool_call(
            2,
            "mneme_scope_tier",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-tier-canon",
                "scope": CANONICAL
            }),
        ),
        mcp_tool_call(
            3,
            "mneme_scope_tier",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-tier-unauth",
                "scope": SECRET
            }),
        ),
        mcp_tool_call(
            4,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-promote-spoof",
                "source_scope": WORKING_DEV,
                "target_scope": CANONICAL,
                "assertion_id": stdio_work_assertion.to_hex(),
                "actor": "spoofed-human",
                "rationale": "must fail actor binding"
            }),
        ),
        mcp_tool_call(
            5,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-promote-unauth-target",
                "source_scope": WORKING_DEV,
                "target_scope": SECRET,
                "assertion_id": stdio_work_assertion.to_hex(),
                "actor": "human-stdio-reviewer",
                "rationale": "must fail unauthorized target scope"
            }),
        ),
        mcp_tool_call(
            6,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "stdio-promote-ok",
                "source_scope": WORKING_DEV,
                "target_scope": CANONICAL,
                "assertion_id": stdio_work_assertion.to_hex(),
                "actor": "human-stdio-reviewer",
                "rationale": "verified via stdio mcp review"
            }),
        ),
    ];

    let mut child = std::process::Command::new(mneme_bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            stdio_session.to_str().ok_or_else(|| fail("session utf8"))?,
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().ok_or_else(|| fail("stdin"))?;
        for req in &stdio_reqs {
            writeln!(stdin, "{req}")?;
        }
    }
    let out = child.wait_with_output()?;
    assert!(
        out.status.success(),
        "stdio mcp stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<serde_json::Value> = String::from_utf8(out.stdout)?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(lines.len(), stdio_reqs.len());

    assert_eq!(lines[0]["result"]["isError"], false, "{}", lines[0]);
    assert_eq!(tool_text_json(&lines[0])?["tier"], "working-agent");

    assert_eq!(lines[1]["result"]["isError"], false, "{}", lines[1]);
    assert_eq!(tool_text_json(&lines[1])?["tier"], "human-gated");

    // Zero cross-scope probing on unauthorized scope!
    assert_eq!(lines[2]["result"]["isError"], true, "{}", lines[2]);
    // Actor spoofing refused!
    assert_eq!(lines[3]["result"]["isError"], true, "{}", lines[3]);
    // Unauthorized target scope refused!
    assert_eq!(lines[4]["result"]["isError"], true, "{}", lines[4]);
    // Authorized promotion succeeds!
    assert_eq!(lines[5]["result"]["isError"], false, "{}", lines[5]);
    let stdio_promoted = tool_text_json(&lines[5])?;
    assert_eq!(stdio_promoted["sourceTier"], "working-agent");
    assert_eq!(stdio_promoted["targetTier"], "human-gated");
    assert_eq!(stdio_promoted["actor"], "human-stdio-reviewer");

    // 2. Test live `mnemed` HTTP MCP with attenuated Ed25519 capability tokens!
    let daemon_session = temp.path().join("daemon-policy-session.json");
    std::fs::write(
        &daemon_session,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "human-daemon-reviewer",
            "workspace_root": root,
            "scopes": [AGENT_BOT, CANONICAL]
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

    let root_key = iroh::SecretKey::from_bytes(&[51_u8; 32]);
    let ro_agent_key = iroh::SecretKey::from_bytes(&[52_u8; 32]);
    let rw_agent_only_key = iroh::SecretKey::from_bytes(&[53_u8; 32]);
    let rw_both_key = iroh::SecretKey::from_bytes(&[54_u8; 32]);
    let now_secs =
        mneme_sync::timestamp_to_epoch_secs(mneme_store::Clock::now(&mneme_store::SystemClock))?;

    let ro_agent = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: ro_agent_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([agent.clone()])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;
    let rw_agent_only = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: rw_agent_only_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([agent.clone()])?,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;
    let rw_both = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: VAULT.to_owned(),
            subject: rw_both_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([agent, canonical])?,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;
    let b64_ro_agent = base64url_encode(&serde_json::to_vec(&ro_agent)?);
    let b64_rw_agent_only = base64url_encode(&serde_json::to_vec(&rw_agent_only)?);
    let b64_rw_both = base64url_encode(&serde_json::to_vec(&rw_both)?);

    let daemon = spawn_daemon(
        &daemon_session,
        &socket,
        &[AGENT_BOT, CANONICAL],
        &root_key.public().to_string(),
        &rev_path,
    )?;

    // Verify `tools/list` advertises both new scope-policy MCP tools on `mnemed`.
    let (status, listed) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_ro_agent,
        &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )?;
    assert_eq!(status, 200);
    let tools = listed["result"]["tools"]
        .as_array()
        .ok_or_else(|| fail("tools"))?;
    assert!(tools.iter().any(|t| t["name"] == "mneme_scope_tier"));
    assert!(tools.iter().any(|t| t["name"] == "mneme_promote_claim"));

    // ReadOnly token on `agent:bot` can query `mneme_scope_tier` for `agent:bot`...
    let (_, tier_ok) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_ro_agent,
        &mcp_tool_call(
            2,
            "mneme_scope_tier",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-tier-agent",
                "scope": AGENT_BOT
            }),
        ),
    )?;
    assert_eq!(tier_ok["result"]["isError"], false, "{tier_ok}");
    assert_eq!(tool_text_json(&tier_ok)?["tier"], "working-agent");

    // ...but CANNOT probe `project:canonical` with `agent:bot`-only token!
    let (_, tier_denied) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_ro_agent,
        &mcp_tool_call(
            3,
            "mneme_scope_tier",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-tier-canon-denied",
                "scope": CANONICAL
            }),
        ),
    )?;
    assert_eq!(tier_denied["result"]["isError"], true);

    // ReadOnly token CANNOT promote!
    let (_, ro_promote) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_ro_agent,
        &mcp_tool_call(
            4,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-ro-promote",
                "source_scope": AGENT_BOT,
                "target_scope": CANONICAL,
                "assertion_id": agent_clean_assertion.to_hex(),
                "actor": "human-daemon-reviewer",
                "rationale": "ro must be denied"
            }),
        ),
    )?;
    assert_eq!(ro_promote["result"]["isError"], true);

    // SyncPush token with ONLY `agent:bot` (missing `project:canonical`) CANNOT promote!
    let (_, partial_scope_promote) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_rw_agent_only,
        &mcp_tool_call(
            5,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-partial-promote",
                "source_scope": AGENT_BOT,
                "target_scope": CANONICAL,
                "assertion_id": agent_clean_assertion.to_hex(),
                "actor": "human-daemon-reviewer",
                "rationale": "missing target scope authorization"
            }),
        ),
    )?;
    assert_eq!(partial_scope_promote["result"]["isError"], true);

    // SyncPush token with BOTH scopes STILL refuses erased transitive ancestry!
    let (_, erased_promote) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_rw_both,
        &mcp_tool_call(
            6,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-erased-promote",
                "source_scope": AGENT_BOT,
                "target_scope": CANONICAL,
                "assertion_id": agent_erased_assertion.to_hex(),
                "actor": "human-daemon-reviewer",
                "rationale": "erased ancestry must fail closed"
            }),
        ),
    )?;
    assert_eq!(erased_promote["result"]["isError"], true);

    // Warm up recall cache on `project:canonical` before promotion to verify writer invalidation!
    let (_, recall_before) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_rw_both,
        &mcp_tool_call(
            7,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-recall-before",
                "scope": CANONICAL,
                "query": "quantized_int8_shard_milestone_zeta",
                "at": "2026-09-01T00:00:00Z"
            }),
        ),
    )?;
    assert_eq!(recall_before["result"]["isError"], false);
    let before_doc = mneme_core::decode_document(
        recall_before["result"]["content"][0]["text"]
            .as_str()
            .ok_or_else(|| fail("before recall text"))?,
    )?;
    let before_candidates = tagged_field(tagged_field(&before_doc, "data")?, "candidates")?
        .as_sequence()
        .ok_or_else(|| fail("before candidates"))?;
    assert!(before_candidates.is_empty());

    // Authorized SyncPush token on BOTH scopes promotes clean `agent:bot` assertion -> `project:canonical`!
    let (_, promote_ok) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_rw_both,
        &mcp_tool_call(
            8,
            "mneme_promote_claim",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-promote-ok",
                "source_scope": AGENT_BOT,
                "target_scope": CANONICAL,
                "assertion_id": agent_clean_assertion.to_hex(),
                "actor": "human-daemon-reviewer",
                "rationale": "human-approved promotion on daemon writer thread"
            }),
        ),
    )?;
    assert_eq!(promote_ok["result"]["isError"], false, "{promote_ok}");
    let promoted_body = tool_text_json(&promote_ok)?;
    assert_eq!(promoted_body["sourceScope"], AGENT_BOT);
    assert_eq!(promoted_body["targetScope"], CANONICAL);
    assert_eq!(promoted_body["sourceTier"], "working-agent");
    assert_eq!(promoted_body["targetTier"], "human-gated");

    // Subsequent recall on `project:canonical` immediately observes the promoted claim (cache invalidated)!
    let (_, recall_after) = http_post_mcp(
        &daemon.http,
        &daemon.token,
        &b64_rw_both,
        &mcp_tool_call(
            9,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "d-recall-after",
                "scope": CANONICAL,
                "query": "quantized_int8_shard_milestone_zeta",
                "at": "2026-09-01T00:00:00Z"
            }),
        ),
    )?;
    assert_eq!(recall_after["result"]["isError"], false, "{recall_after}");
    let after_doc = mneme_core::decode_document(
        recall_after["result"]["content"][0]["text"]
            .as_str()
            .ok_or_else(|| fail("after recall text"))?,
    )?;
    let after_texts: String = tagged_field(tagged_field(&after_doc, "data")?, "candidates")?
        .as_sequence()
        .ok_or_else(|| fail("after candidates"))?
        .iter()
        .filter_map(|item| {
            item.as_dictionary()
                .and_then(|d| d.get(&mneme_core::Value::symbol("text")))
                .and_then(mneme_core::Value::as_string)
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        after_texts.contains("quantized_int8_shard_milestone_zeta"),
        "expected promoted assertion in canonical recall after cache invalidation, got: {after_texts}"
    );

    Ok(())
}
