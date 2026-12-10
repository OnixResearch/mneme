//! End-to-end tests for content-free fleet MCP operation tracing (`#171`)
//! and `mneme eval fleet-trace` analysis / `#17` workload-profile generation.

use std::io::{BufRead as _, Read as _, Write as _};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const AT: &str = "1970-01-01T00:00:00.000002Z";
const SCOPE: &str = "project:cedar";
const SECRET_CANARY_QUERY: &str = "CANARY_SECRET_AGENT_QUERY_77319";
const SECRET_CANARY_NOTE: &str = "CANARY_SECRET_NOTE_CONTENT_55821";
const SECRET_CANARY_TASK: &str = "CANARY_SECRET_TASK_TEXT_99044";

fn fail(message: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    message.into().into()
}

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

fn mnemed_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mnemed")
}

fn symbol(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

fn scope_id() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn create_workspace_and_session(
    root: &std::path::Path,
    session_path: &std::path::Path,
) -> TestResult<mneme_core::WorkspaceRevisionId> {
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        Box::new(mneme_store::NoFaults),
    );
    let workspace = mneme_store::Workspace::create(root, config)?;
    let revision = workspace.current_revision()?;
    let session = serde_json::json!({
        "principal": "fleet-pilot",
        "workspace_root": root.display().to_string(),
        "scopes": [SCOPE],
    });
    std::fs::write(session_path, serde_json::to_vec_pretty(&session)?)?;
    Ok(revision)
}

fn command_doc(operation: &str, payload: mneme_core::Value) -> serde_json::Value {
    mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            symbol("format"),
            mneme_core::Value::string("mneme.agent-command"),
        ),
        (symbol("version"), mneme_core::Value::integer(1)),
        (
            symbol("request-id"),
            mneme_core::Value::string(format!("fleet-{operation}")),
        ),
        (symbol("operation"), mneme_core::Value::symbol(operation)),
        (symbol("payload"), payload),
    ]))
}

fn seed_record_command(base: mneme_core::WorkspaceRevisionId) -> TestResult<serde_json::Value> {
    let source = mneme_core::fixtures::source_revision();
    let pinned = mneme_core::Reference::Pinned {
        target: source.record_id,
        revision: source.revision_id,
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value();
    let mut records: Vec<mneme_core::Value> = mneme_core::fixtures::fixture_batch()
        .into_iter()
        .map(|mut record| {
            if record.kind == mneme_core::RecordKind::Evidence {
                record.payload.insert(symbol("source"), pinned.clone());
            }
            record.to_value()
        })
        .collect();
    let checkpoint = mneme_memory::build_checkpoint(
        mneme_core::RecordId::from_bytes([0xd1_u8; 16]),
        mneme_core::RevisionId::from_bytes([0xd2_u8; 16]),
        &scope_id()?,
        mneme_memory::CheckpointOptions {
            goal: SECRET_CANARY_NOTE,
            state: "waiting",
            episodes: &[],
            verified_outcomes: &[],
            revision: base,
            note: Some(SECRET_CANARY_NOTE),
        },
    )
    .into_envelope(mneme_core::RecordedTime::new(
        mneme_core::Timestamp::from_nanos(5_000),
        5,
    ));
    records.push(checkpoint.to_value());
    let source_blob = mneme_core::Value::symbol_dictionary([
        (
            symbol("bytes"),
            mneme_core::Value::bytes(mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec()),
        ),
        (
            symbol("media-type"),
            mneme_core::Value::string("text/asciidoc"),
        ),
    ]);
    Ok(command_doc(
        "record",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), scope_id()?.to_value()),
            (symbol("base-revision"), base.to_value()),
            (
                symbol("idempotency-key"),
                mneme_core::Value::string("fleet-seed-1"),
            ),
            (symbol("records"), mneme_core::Value::sequence(records)),
            (
                symbol("sources"),
                mneme_core::Value::sequence(vec![source_blob]),
            ),
        ]),
    ))
}

fn send_stdio_rpc(
    stdin: &mut std::process::ChildStdin,
    stdout: &mut std::io::BufReader<std::process::ChildStdout>,
    request: &serde_json::Value,
) -> TestResult<serde_json::Value> {
    writeln!(stdin, "{request}")?;
    stdin.flush()?;
    let mut line = String::new();
    let read = stdout.read_line(&mut line)?;
    if read == 0 {
        return Err(fail("MCP server closed stdout unexpectedly"));
    }
    Ok(serde_json::from_str(&line)?)
}

#[test]
fn stdio_mcp_trace_is_content_free_and_feeds_eval_fleet_trace() -> TestResult {
    let dir = tempfile::tempdir()?;
    let vault = dir.path().join("vault");
    let session = dir.path().join("session.json");
    let trace_path = dir.path().join("fleet-trace.jsonl");
    let report_path = dir.path().join("report.json");
    let sustained_path = dir.path().join("sustained.json");

    let base = create_workspace_and_session(&vault, &session)?;

    let mut child = std::process::Command::new(mneme_bin())
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            session.to_str().ok_or("session path utf8")?,
            "--trace-log",
            trace_path.to_str().ok_or("trace path utf8")?,
            "--trace-harness",
            "omp",
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;

    let mut stdin = child.stdin.take().ok_or("child stdin")?;
    let mut stdout = std::io::BufReader::new(child.stdout.take().ok_or("child stdout")?);

    // 1. initialize
    let init = send_stdio_rpc(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }),
    )?;
    assert!(init.get("result").is_some());

    // 2. record via mneme_command with secret canary text in source blob
    let record_resp = send_stdio_rpc(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "mneme_command",
                "arguments": { "document": seed_record_command(base)? }
            }
        }),
    )?;
    assert_eq!(record_resp["result"]["isError"], false);

    // 3. mneme_recall with canary query text
    let recall_resp = send_stdio_rpc(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "mneme_recall",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "recall-1",
                    "scope": SCOPE,
                    "query": format!("SQLite {SECRET_CANARY_QUERY}"),
                    "at": AT,
                    "temporal": "current",
                    "modes": ["lexical"]
                }
            }
        }),
    )?;
    assert_eq!(recall_resp["result"]["isError"], false);

    // 4. mneme_compile_context with canary task text
    let compile_resp = send_stdio_rpc(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "mneme_compile_context",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "compile-1",
                    "scope": SCOPE,
                    "task": format!("Cedar SQLite {SECRET_CANARY_TASK}"),
                    "as_of": AT
                }
            }
        }),
    )?;
    assert_eq!(compile_resp["result"]["isError"], false);

    // 5. Follow-up mneme_explain citing the fixture assertion record ID
    let assertion_id = mneme_core::fixtures::assertion_id().to_hex();
    let explain_resp = send_stdio_rpc(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "mneme_explain",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "explain-1",
                    "scope": SCOPE,
                    "assertion": assertion_id
                }
            }
        }),
    )?;
    assert!(explain_resp.get("result").is_some());

    // 6. Unauthorized scope refusal -> canonical error_kind, no secret scope leakage
    let denied_resp = send_stdio_rpc(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "mneme_recall",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "denied-1",
                    "scope": "user:canary-private-scope-8821",
                    "query": SECRET_CANARY_QUERY,
                    "at": AT,
                    "temporal": "current",
                    "modes": ["lexical"]
                }
            }
        }),
    )?;
    assert_eq!(denied_resp["result"]["isError"], true);

    drop(stdin);
    let status = child.wait()?;
    assert!(status.success());

    // Inspect raw JSONL trace: strict zero content leakage.
    let raw_trace = std::fs::read_to_string(&trace_path)?;
    assert!(!raw_trace.contains(SECRET_CANARY_QUERY));
    assert!(!raw_trace.contains(SECRET_CANARY_NOTE));
    assert!(!raw_trace.contains(SECRET_CANARY_TASK));
    assert!(!raw_trace.contains("canary-private-scope-8821"));
    assert!(!raw_trace.contains("SQLite"));
    assert!(!raw_trace.contains(&vault.display().to_string()));

    let records = mneme_eval::fleettrace::parse_jsonl(&raw_trace)?;
    assert_eq!(records.len(), 6);
    assert_eq!(records[0].operation, "initialize");
    assert_eq!(records[0].harness, "omp");
    assert_eq!(records[1].operation, "mneme_command:record");
    assert!(records[1].record_count >= 1);
    assert_eq!(records[2].operation, "mneme_recall");
    assert_eq!(records[2].scope.as_deref(), Some(SCOPE));
    assert_eq!(records[3].operation, "mneme_compile_context");
    assert_eq!(records[4].operation, "mneme_explain");
    assert!(records[4].cited_record_ids.contains(&assertion_id));
    assert_eq!(
        records[5].status,
        mneme_eval::fleettrace::TraceStatus::ToolError
    );
    assert_eq!(records[5].error_kind.as_deref(), Some("denied"));
    assert!(
        records[5]
            .scope
            .as_deref()
            .is_some_and(|scope| scope.starts_with("scope:blake3:"))
    );

    // Run `mneme eval fleet-trace` CLI against the recorded JSONL trace.
    let eval_output = std::process::Command::new(mneme_bin())
        .args([
            "eval",
            "fleet-trace",
            trace_path.to_str().ok_or("trace path utf8")?,
            "--report",
            report_path.to_str().ok_or("report path utf8")?,
            "--sustained-config",
            sustained_path.to_str().ok_or("sustained path utf8")?,
            "--storage-medium",
            "local-nvme",
        ])
        .output()?;
    assert!(
        eval_output.status.success(),
        "eval fleet-trace failed: {}",
        String::from_utf8_lossy(&eval_output.stderr)
    );
    let human = String::from_utf8(eval_output.stdout)?;
    assert!(human.contains("Fleet Trace Summary"));
    assert!(human.contains("mneme_recall"));

    // Verify full report JSON and `#17` sustained parameters JSON.
    let report: mneme_eval::fleettrace::FleetTraceReport =
        serde_json::from_slice(&std::fs::read(&report_path)?)?;
    assert_eq!(report.total_events, 6);
    assert_eq!(report.tool_error_events, 1);

    let sustained_params: mneme_eval::fleettrace::SustainedParameters =
        serde_json::from_slice(&std::fs::read(&sustained_path)?)?;
    assert!(sustained_params.live_records >= sustained_params.scopes);
    assert!(sustained_params.scopes >= 1);
    assert!(sustained_params.repetitions >= 1);
    assert_eq!(sustained_params.storage_medium, "local-nvme");
    Ok(())
}

#[test]
fn daemon_http_mcp_env_var_trace_records_without_content_leakage() -> TestResult {
    let dir = tempfile::tempdir()?;
    let vault = dir.path().join("vault");
    let session = dir.path().join("session.json");
    let sock_dir = dir.path().join("run");
    std::fs::create_dir_all(&sock_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&sock_dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let socket = sock_dir.join("mnemed.sock");
    let trace_path = dir.path().join("http-trace.jsonl");

    let _base = create_workspace_and_session(&vault, &session)?;

    let mut daemon = std::process::Command::new(mnemed_bin())
        .args([
            "serve",
            "--session",
            session.to_str().ok_or("session path utf8")?,
            "--socket",
            socket.to_str().ok_or("socket path utf8")?,
            "--http",
            "127.0.0.1:0",
            "--http-scope",
            SCOPE,
        ])
        .env(mneme_cli::mcptrace::ENV_TRACE_PATH, &trace_path)
        .env(mneme_cli::mcptrace::ENV_TRACE_HARNESS, "claude-code")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;

    let mut ready_line = String::new();
    let mut reader = std::io::BufReader::new(daemon.stdout.take().ok_or("daemon stdout")?);
    let read = reader.read_line(&mut ready_line)?;
    if read == 0 {
        let _ = daemon.kill();
        let output = daemon.wait_with_output()?;
        return Err(fail(format!(
            "mnemed exited early: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let ready: serde_json::Value = serde_json::from_str(&ready_line)?;
    let http_addr = ready["http"]
        .as_str()
        .ok_or("daemon ready line missing http address")?;
    let token_file = ready["tokenFile"]
        .as_str()
        .ok_or("daemon ready line missing tokenFile")?;
    let token = std::fs::read_to_string(token_file)?.trim().to_owned();

    // Send one HTTP POST /mcp recall request with a secret canary query.
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": "mneme_recall",
            "arguments": {
                "contract_version": 1,
                "request_id": "http-recall-1",
                "scope": SCOPE,
                "query": SECRET_CANARY_QUERY,
                "at": AT,
                "temporal": "current",
                "modes": ["lexical"]
            }
        }
    })
    .to_string();

    let mut stream = std::net::TcpStream::connect(http_addr)?;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {http_addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    assert!(response.starts_with("HTTP/1.1 200 OK"));

    let _ = daemon.kill();
    let _ = daemon.wait();

    let raw_trace = std::fs::read_to_string(&trace_path)?;
    assert!(!raw_trace.contains(SECRET_CANARY_QUERY));
    assert!(!raw_trace.contains(&token));

    let records = mneme_eval::fleettrace::parse_jsonl(&raw_trace)?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].harness, "claude-code");
    assert_eq!(
        records[0].transport,
        mneme_eval::fleettrace::TraceTransport::Http
    );
    assert_eq!(records[0].operation, "mneme_recall");
    assert_eq!(records[0].scope.as_deref(), Some(SCOPE));
    assert_eq!(records[0].status, mneme_eval::fleettrace::TraceStatus::Ok);
    Ok(())
}
