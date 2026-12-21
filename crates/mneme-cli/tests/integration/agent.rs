//! CLI and local stdio MCP conformance for the shared agent API.
#![allow(unknown_lints, no_unwrap)]
#![allow(clippy::expect_used)]

use std::io::BufRead;
use std::io::Write;

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn command(operation: &str, payload: mneme_core::Value) -> serde_json::Value {
    mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("format"),
            mneme_core::Value::string("mneme.agent-command"),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::integer(1),
        ),
        (
            mneme_core::Symbol::from("request-id"),
            mneme_core::Value::string(format!("test-{operation}")),
        ),
        (
            mneme_core::Symbol::from("operation"),
            mneme_core::Value::symbol(operation),
        ),
        (mneme_core::Symbol::from("payload"), payload),
    ]))
}

fn record_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    record_command_with_records(base, "cli-record", mneme_core::fixtures::fixture_batch())
}

fn record_command_with_records(
    base: mneme_core::WorkspaceRevisionId,
    key: &str,
    records: Vec<mneme_core::RecordEnvelope>,
) -> serde_json::Value {
    // Evidence must pin the exact source revision it cites, so the shared
    // fixture batch is re-pinned here: an unpinned reference would resolve to
    // whatever revision is current and silently move the quotation.
    let source = mneme_core::fixtures::source_revision();
    let pinned_source = mneme_core::Reference::Pinned {
        target: source.record_id,
        revision: source.revision_id,
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value();
    let records: Vec<mneme_core::Value> = records
        .iter()
        .map(|record| {
            let mut record = record.clone();
            if record.kind == mneme_core::RecordKind::Evidence {
                let _ = record
                    .payload
                    .insert(mneme_core::Symbol::from("source"), pinned_source.clone());
            }
            record.to_value()
        })
        .collect();
    command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string(key),
            ),
            (
                mneme_core::Symbol::from("records"),
                mneme_core::Value::sequence(records),
            ),
            (
                mneme_core::Symbol::from("sources"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol_dictionary([
                    (
                        mneme_core::Symbol::from("bytes"),
                        mneme_core::Value::bytes(
                            mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
                        ),
                    ),
                    (
                        mneme_core::Symbol::from("media-type"),
                        mneme_core::Value::string("text/asciidoc"),
                    ),
                ])]),
            ),
        ]),
    )
}

fn accept_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "accept",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("cli-accept"),
            ),
            (
                mneme_core::Symbol::from("assertion"),
                mneme_core::fixtures::proposed_assertion()
                    .record_id
                    .to_value(),
            ),
            (
                mneme_core::Symbol::from("decision"),
                mneme_core::RecordId::from_bytes([0xa1; 16]).to_value(),
            ),
            (
                mneme_core::Symbol::from("decision-revision"),
                mneme_core::RevisionId::from_bytes([0xa2; 16]).to_value(),
            ),
            (
                mneme_core::Symbol::from("accepted-revision"),
                mneme_core::RevisionId::from_bytes([0xa3; 16]).to_value(),
            ),
            (
                mneme_core::Symbol::from("policy"),
                mneme_core::Value::string("agent-api/v1"),
            ),
            (
                mneme_core::Symbol::from("rationale"),
                mneme_core::Value::string("CLI conformance"),
            ),
        ]),
    )
}

fn recall_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "recall",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("revision"), base.to_value()),
            (
                mneme_core::Symbol::from("query"),
                mneme_core::Value::string("SQLite"),
            ),
            (
                mneme_core::Symbol::from("at"),
                mneme_core::Value::string("1970-01-01T00:00:00.000002Z"),
            ),
            (
                mneme_core::Symbol::from("temporal"),
                // Enumerated request members travel as symbols, like every
                // other enumerated member of the command schema.
                mneme_core::Value::symbol("current"),
            ),
            (
                mneme_core::Symbol::from("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
            ),
        ]),
    )
}

fn budgeted_recall_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "recall",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("revision"), base.to_value()),
            (
                mneme_core::Symbol::from("query"),
                mneme_core::Value::string("SQLite"),
            ),
            (
                mneme_core::Symbol::from("at"),
                mneme_core::Value::string("1970-01-01T00:00:00.000002Z"),
            ),
            (
                mneme_core::Symbol::from("temporal"),
                mneme_core::Value::symbol("current"),
            ),
            (
                mneme_core::Symbol::from("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
            ),
            (
                mneme_core::Symbol::from("max-items"),
                mneme_core::Value::integer(4),
            ),
            (
                mneme_core::Symbol::from("max-context-bytes"),
                mneme_core::Value::integer(256),
            ),
            (
                mneme_core::Symbol::from("max-quote-bytes"),
                mneme_core::Value::integer(64),
            ),
            (
                mneme_core::Symbol::from("max-time-ms"),
                mneme_core::Value::integer(250),
            ),
        ]),
    )
}

fn semantic_recall_command(
    base: mneme_core::WorkspaceRevisionId,
    allow_fallback: bool,
) -> serde_json::Value {
    command(
        "recall",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("revision"), base.to_value()),
            (
                mneme_core::Symbol::from("query"),
                mneme_core::Value::string("SQLite"),
            ),
            (
                mneme_core::Symbol::from("at"),
                mneme_core::Value::string("1970-01-01T00:00:00.000002Z"),
            ),
            (
                mneme_core::Symbol::from("temporal"),
                mneme_core::Value::symbol("current"),
            ),
            (
                mneme_core::Symbol::from("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("semantic")]),
            ),
            (
                mneme_core::Symbol::from("allow-fallback"),
                mneme_core::Value::Boolean(allow_fallback),
            ),
        ]),
    )
}

fn explain_command(assertion: mneme_core::RecordId) -> serde_json::Value {
    command(
        "explain",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("assertion"), assertion.to_value()),
        ]),
    )
}

fn resume_command(checkpoint: mneme_core::RecordId) -> serde_json::Value {
    command(
        "resume",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (
                mneme_core::Symbol::from("checkpoint"),
                checkpoint.to_value(),
            ),
        ]),
    )
}

fn proposal_inspect_command(assertion: mneme_core::RecordId) -> serde_json::Value {
    command(
        "proposal.inspect",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("assertion"), assertion.to_value()),
        ]),
    )
}

fn revise_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "revise",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("typed-revise"),
            ),
            (
                mneme_core::Symbol::from("assertion"),
                mneme_core::fixtures::assertion_id().to_value(),
            ),
            (
                mneme_core::Symbol::from("action"),
                mneme_core::Value::symbol("dispute"),
            ),
            (
                mneme_core::Symbol::from("rationale"),
                mneme_core::Value::string("disputed through typed MCP"),
            ),
            (
                mneme_core::Symbol::from("decision"),
                mneme_core::RecordId::from_bytes([0xb1; 16]).to_value(),
            ),
            (
                mneme_core::Symbol::from("decision-revision"),
                mneme_core::RevisionId::from_bytes([0xb2; 16]).to_value(),
            ),
            (
                mneme_core::Symbol::from("revised-revision"),
                mneme_core::RevisionId::from_bytes([0xb3; 16]).to_value(),
            ),
        ]),
    )
}

fn forget_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "forget",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("typed-forget"),
            ),
            (
                mneme_core::Symbol::from("selector"),
                mneme_core::Value::symbol_dictionary([
                    (
                        mneme_core::Symbol::from("kind"),
                        mneme_core::Value::symbol("source"),
                    ),
                    (
                        mneme_core::Symbol::from("target"),
                        mneme_core::fixtures::source_revision_id().to_value(),
                    ),
                ]),
            ),
        ]),
    )
}

fn reason_query_command() -> serde_json::Value {
    command(
        "reason.query",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (
                mneme_core::Symbol::from("mode"),
                mneme_core::Value::symbol("ground-test"),
            ),
            (
                mneme_core::Symbol::from("goal"),
                mneme_core::Value::symbol_dictionary([
                    (
                        mneme_core::Symbol::from("predicate"),
                        mneme_core::Value::string("mcp_regression"),
                    ),
                    (
                        mneme_core::Symbol::from("terms"),
                        mneme_core::Value::sequence(Vec::new()),
                    ),
                ]),
            ),
            (
                mneme_core::Symbol::from("variables"),
                mneme_core::Value::sequence(Vec::new()),
            ),
            (
                mneme_core::Symbol::from("rules"),
                mneme_core::Value::sequence(Vec::new()),
            ),
            (
                mneme_core::Symbol::from("assumptions"),
                mneme_core::Value::sequence(Vec::new()),
            ),
            (
                mneme_core::Symbol::from("features"),
                mneme_core::Value::sequence(Vec::new()),
            ),
            (
                mneme_core::Symbol::from("limits"),
                mneme_core::Value::symbol_dictionary([
                    (
                        mneme_core::Symbol::from("max-time-ms"),
                        mneme_core::Value::integer(100),
                    ),
                    (
                        mneme_core::Symbol::from("max-solutions"),
                        mneme_core::Value::integer(1),
                    ),
                    (
                        mneme_core::Symbol::from("max-output-bytes"),
                        mneme_core::Value::integer(1024),
                    ),
                ]),
            ),
        ]),
    )
}

fn digest_forget_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "forget",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("typed-forget-digest"),
            ),
            (
                mneme_core::Symbol::from("selector"),
                mneme_core::Value::symbol_dictionary([
                    (
                        mneme_core::Symbol::from("kind"),
                        mneme_core::Value::symbol("digest"),
                    ),
                    (
                        mneme_core::Symbol::from("target"),
                        mneme_core::ContentDigest::of_source_bytes(
                            mneme_core::fixtures::SOURCE_TEXT.as_bytes(),
                        )
                        .to_value(),
                    ),
                ]),
            ),
        ]),
    )
}

fn checkpoint_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    let checkpoint = mneme_memory::build_checkpoint(
        mneme_core::RecordId::from_bytes([0xc1; 16]),
        mneme_core::RevisionId::from_bytes([0xc2; 16]),
        &scope(),
        mneme_memory::CheckpointOptions {
            goal: "complete the typed MCP smoke task",
            state: "waiting",
            episodes: &[],
            verified_outcomes: &[],
            revision: base,
            note: Some("synthetic checkpoint"),
        },
    )
    .into_envelope(mneme_core::RecordedTime::new(
        mneme_core::Timestamp::from_nanos(5_000),
        5,
    ));
    command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("typed-checkpoint"),
            ),
            (
                mneme_core::Symbol::from("records"),
                mneme_core::Value::sequence(vec![checkpoint.to_value()]),
            ),
            (
                mneme_core::Symbol::from("sources"),
                mneme_core::Value::sequence(Vec::new()),
            ),
        ]),
    )
}

struct Environment {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: std::path::PathBuf,
}

impl Environment {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("workspace");
        mneme_store::Workspace::create(
            &root,
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .expect("workspace");
        let session = temp.path().join("session.json");
        std::fs::write(
            &session,
            serde_json::to_vec(&serde_json::json!({
                "principal": "cli-agent",
                "workspace_root": root,
                "scopes": ["project:cedar"]
            }))
            .expect("session JSON"),
        )
        .expect("session file");
        Environment {
            _temp: temp,
            root,
            session,
        }
    }

    fn revision(&self) -> mneme_core::WorkspaceRevisionId {
        mneme_store::Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace")
        .current_revision()
        .expect("revision")
    }

    fn snapshot(&self) -> mneme_store::Snapshot {
        mneme_store::Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("workspace")
        .snapshot()
        .expect("snapshot")
    }

    /// Replace the authorized scopes in the session document.
    fn set_scopes(&self, scopes: &[&str]) {
        std::fs::write(
            &self.session,
            serde_json::to_vec(&serde_json::json!({
                "principal": "cli-agent",
                "workspace_root": self.root.clone(),
                "scopes": scopes
            }))
            .expect("session JSON"),
        )
        .expect("session rewrite");
    }

    /// Serve MCP from this environment.
    fn serve(&self) -> std::process::Child {
        self.serve_with(&[])
    }

    /// Serve MCP with extra host-owned options, such as a semantic backend.
    fn serve_with(&self, extra: &[&str]) -> std::process::Child {
        std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
            .args([
                "agent",
                "mcp",
                "--full-catalog",
                "--session",
                self.session.to_str().expect("session path"),
            ])
            .env_remove("MNEME_MCP_CODE_MODE")
            .args(extra)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("MCP process")
    }

    fn execute(
        &self,
        document: &serde_json::Value,
    ) -> (bool, mneme_core::Value, serde_json::Value) {
        let path = self.session.with_extension("command.json");
        std::fs::write(&path, serde_json::to_vec_pretty(document).expect("json"))
            .expect("command file");
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
            .args([
                "agent",
                "execute",
                "--session",
                self.session.to_str().expect("session path"),
                path.to_str().expect("command path"),
            ])
            .output()
            .expect("CLI command");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "CLI failed: {} / {}",
            stdout,
            String::from_utf8_lossy(&output.stderr)
        );
        let document: serde_json::Value =
            serde_json::from_str(&stdout).expect("tagged result JSON");
        let value = mneme_core::decode_document(&stdout).expect("tagged result");
        (output.status.success(), value, document)
    }

    fn api_execute(&self, document: &serde_json::Value) -> mneme_api::CallResponse {
        let text = serde_json::to_string(document).expect("command JSON");
        let command = mneme_api::decode(&text).expect("valid command");
        let session = mneme_api::LocalSession::load(&self.session).expect("API session");
        mneme_api::ApiService::new(session).execute(&command)
    }
}

/// Read one JSON-RPC frame from the server.
fn frame(
    lines: &mut std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
) -> serde_json::Value {
    serde_json::from_str(&lines.next().expect("frame line").expect("frame read"))
        .expect("frame JSON")
}

/// The tool result one `tools/call` frame carries.
fn tool_text(frame: &serde_json::Value) -> String {
    frame["result"]["content"][0]["text"]
        .as_str()
        .expect("tool text")
        .to_owned()
}

#[test]
fn cli_and_mcp_share_commands_and_results() {
    let environment = Environment::new();
    let base = environment.revision();
    let (_, recorded, _) = environment.execute(&record_command(base));
    let revision = response_revision(&recorded);
    let (_, accepted, _) = environment.execute(&accept_command(revision));
    let accepted_revision = response_revision(&accepted);
    let (_, direct_recall, _) = environment.execute(&recall_command(accepted_revision));
    let reason_query = reason_query_command();
    let direct_reason_query = environment.api_execute(&reason_query);
    assert!(
        !direct_reason_query.ok,
        "unconfigured reasoning must be disabled"
    );

    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "agent",
            "mcp",
            "--full-catalog",
            "--session",
            environment.session.to_str().expect("session path"),
        ])
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("MCP process");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})
        )
        .expect("initialize");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "name":"mneme_command",
                "arguments":{"document": recall_command(accepted_revision)}
            }})
        )
        .expect("call");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
                "name":"mneme_command",
                "arguments":{"document": reason_query}
            }})
        )
        .expect("reason query call");
        stdin.flush().expect("flush");
    }
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    let init: serde_json::Value =
        serde_json::from_str(&lines.next().expect("init line").expect("line"))
            .expect("init response");
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    let call: serde_json::Value =
        serde_json::from_str(&lines.next().expect("call line").expect("line"))
            .expect("call response");
    assert_eq!(call["id"], 2);
    let text = call["result"]["content"][0]["text"]
        .as_str()
        .expect("tool text");
    let mcp_value = mneme_core::decode_document(text).expect("MCP tagged result");
    assert_eq!(mcp_value, direct_recall);
    let reason_call: serde_json::Value =
        serde_json::from_str(&lines.next().expect("reason line").expect("line"))
            .expect("reason response");
    assert_eq!(reason_call["id"], 3);
    assert_eq!(reason_call["result"]["isError"], true);
    let reason_value = mneme_core::decode_document(tool_text(&reason_call).as_str())
        .expect("generic reason response");
    let reason_data = mcp_value_field(&reason_value, "data");
    assert_eq!(
        mcp_value_field(reason_data, "mode")
            .as_symbol()
            .expect("reason mode")
            .as_str(),
        "ground-test"
    );
    assert_eq!(
        mcp_value_field(reason_data, "status")
            .as_symbol()
            .expect("reason status")
            .as_str(),
        "disabled"
    );
    assert_eq!(reason_value, direct_reason_query.value);
    let status = child.wait().expect("wait");
    assert!(status.success());
}

fn response_revision(value: &mneme_core::Value) -> mneme_core::WorkspaceRevisionId {
    let data = value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol("data")))
        .expect("data");
    let revision = data
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol("revision")))
        .expect("revision");
    mneme_core::WorkspaceRevisionId::from_value(revision, &mneme_core::Path::root())
        .expect("revision id")
}

#[test]
fn mcp_transport_errors_keep_the_session_alive() {
    let environment = Environment::new();
    let mut child = environment.serve();
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        // A stray non-UTF-8 byte must not end the session.
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"ping\",\"x\":\"\xff\"}\n")
            .expect("non-UTF-8 line");
        // A batch, a bare value and a truncated line are each answered.
        stdin
            .write_all(b"[{\"jsonrpc\":\"2.0\",\"id\":20,\"method\":\"ping\"}]\n")
            .expect("batch line");
        stdin.write_all(b"5\n").expect("bare value");
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"\n")
            .expect("truncated line");
        // The next well-formed request is still answered.
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":12,"method":"ping"})
        )
        .expect("ping");
        stdin.flush().expect("flush");
    }
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    let invalid_utf8 = frame(&mut lines);
    assert_eq!(invalid_utf8["error"]["code"], -32700);
    assert!(invalid_utf8["id"].is_null());
    let batch = frame(&mut lines);
    assert_eq!(batch["error"]["code"], -32600);
    assert!(batch["id"].is_null());
    let bare = frame(&mut lines);
    assert_eq!(bare["error"]["code"], -32600);
    let truncated = frame(&mut lines);
    assert_eq!(truncated["error"]["code"], -32700);
    assert!(truncated["id"].is_null());
    let ping = frame(&mut lines);
    assert_eq!(ping["id"], 12);
    assert!(ping["result"].is_object());
    assert!(child.wait().expect("wait").success());
}

#[test]
fn mcp_refuses_a_repeated_document_member_without_mutating() {
    let environment = Environment::new();
    let base = environment.revision();
    let mut child = environment.serve();
    let mut document = serde_json::to_string(&record_command(base)).expect("command document text");
    // A repeated member is visible only in the raw text; the parsed document
    // keeps the last spelling, so the adapter must hand over the original text.
    let close = document.rfind('}').expect("document object close");
    document.insert_str(close, ",\"version\":2");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"id\":31,\"method\":\"tools/call\",\"params\":{{\"name\":\"mneme_command\",\"arguments\":{{\"document\":{document}}}}}}}"
        )
        .expect("repeat call");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":32,"method":"ping"})
        )
        .expect("ping");
        stdin.flush().expect("flush");
    }
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    let call = frame(&mut lines);
    assert_eq!(call["id"], 31);
    assert_eq!(call["result"]["isError"], true);
    let ping = frame(&mut lines);
    assert_eq!(ping["id"], 32);
    assert!(child.wait().expect("wait").success());
    assert_eq!(
        environment.revision(),
        base,
        "a refused request must not mutate the workspace"
    );
}

#[test]
fn mcp_reloads_the_session_scopes_before_each_call() {
    let environment = Environment::new();
    let base = environment.revision();
    let mut child = environment.serve();
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":41,"method":"tools/call","params":{
                "name":"mneme_command",
                "arguments":{"document": recall_command(base)}
            }})
        )
        .expect("first call");
        stdin.flush().expect("flush");
    }
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    let allowed = frame(&mut lines);
    assert_eq!(allowed["id"], 41);
    assert_eq!(allowed["result"]["isError"], false);

    // Removing the scope from the session file must take effect without a
    // server restart.
    environment.set_scopes(&["project:birch"]);
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":42,"method":"tools/call","params":{
                "name":"mneme_command",
                "arguments":{"document": recall_command(base)}
            }})
        )
        .expect("second call");
        stdin.flush().expect("flush");
    }
    let denied = frame(&mut lines);
    assert_eq!(denied["id"], 42);
    assert_eq!(denied["result"]["isError"], true);
    assert!(
        !tool_text(&denied).contains("SQLite"),
        "a removed scope must not serve content"
    );
    assert!(child.wait().expect("wait").success());
}

#[test]
fn mcp_rejects_an_over_long_request_line_and_keeps_serving() {
    let environment = Environment::new();
    let mut child = environment.serve();
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        let mut line = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"pad\":\"".to_vec();
        line.extend(std::iter::repeat_n(b'a', 1_100_000));
        line.extend_from_slice(b"\"}\n");
        stdin.write_all(&line).expect("over-long line");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":52,"method":"ping"})
        )
        .expect("ping");
        stdin.flush().expect("flush");
    }
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    let rejected = frame(&mut lines);
    assert_eq!(rejected["error"]["code"], -32600);
    assert!(rejected["id"].is_null());
    let ping = frame(&mut lines);
    assert_eq!(ping["id"], 52);
    assert!(ping["result"].is_object());
    assert!(child.wait().expect("wait").success());
}

#[test]
fn beliefs_label_the_revision_they_were_computed_from() {
    let environment = Environment::new();
    let base = environment.revision();
    let (_, recorded, _) = environment.execute(&record_command(base));
    let proposed_revision = response_revision(&recorded);

    let root = environment.root.clone();
    let reader = std::thread::spawn(move || {
        let mut samples = Vec::with_capacity(24);
        for _ in 0..24 {
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
                .args([
                    "memory",
                    "beliefs",
                    root.to_str().expect("root path"),
                    "--scope",
                    "project:cedar",
                    "--at",
                    "2026-11-10T00:00:00Z",
                ])
                .output()
                .expect("beliefs run");
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let report: serde_json::Value =
                serde_json::from_slice(&output.stdout).expect("beliefs JSON");
            samples.push((
                report["revision"]
                    .as_str()
                    .expect("revision label")
                    .to_owned(),
                report["beliefs"].as_array().expect("beliefs").len(),
            ));
        }
        samples
    });
    std::thread::sleep(std::time::Duration::from_millis(120));
    let (_, accepted, _) = environment.execute(&accept_command(proposed_revision));
    let accepted_revision = response_revision(&accepted);
    let samples = reader.join().expect("reader");

    // One revision must always report one belief set: a label taken from a
    // later read would pair a revision with the beliefs of its predecessor.
    let mut observed = std::collections::BTreeMap::new();
    for (revision, count) in samples {
        match observed.entry(revision) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(count);
            }
            std::collections::btree_map::Entry::Occupied(entry) => {
                assert_eq!(
                    *entry.get(),
                    count,
                    "revision {} reported two different belief counts",
                    entry.key()
                );
            }
        }
    }
    assert!(!observed.is_empty(), "the reader produced no samples");
    let is_named_proposed = observed.contains_key(&proposed_revision.to_hex());
    let is_named_accepted = observed.contains_key(&accepted_revision.to_hex());
    let is_named_a_committed_revision = is_named_proposed || is_named_accepted;
    assert!(
        is_named_a_committed_revision,
        "samples named no committed revision: {observed:?}"
    );
}

/// One served MCP session: the child plus its framed stdout reader.
struct Session {
    child: std::process::Child,
    lines: std::io::Lines<std::io::BufReader<std::process::ChildStdout>>,
}

impl Session {
    fn start(environment: &Environment) -> Self {
        Self::from_child(environment.serve())
    }

    fn from_child(mut child: std::process::Child) -> Self {
        let stdout = child.stdout.take().expect("stdout");
        Session {
            child,
            lines: std::io::BufReader::new(stdout).lines(),
        }
    }

    /// Serve one `mneme_command` call and return its result document text.
    fn command(&mut self, id: u64, document: &serde_json::Value) -> String {
        let response = self.call(
            id,
            "mneme_command",
            serde_json::json!({"document": document}),
        );
        assert_eq!(
            response["result"]["isError"], false,
            "call {id} failed: {response}"
        );
        tool_text(&response)
    }

    fn call(&mut self, id: u64, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        {
            let stdin = self.child.stdin.as_mut().expect("stdin");
            writeln!(
                stdin,
                "{}",
                serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
                    "name":name,
                    "arguments": arguments
                }})
            )
            .expect("call frame");
            stdin.flush().expect("flush");
        }
        let response = frame(&mut self.lines);
        assert_eq!(response["id"], id);
        response
    }

    fn raw_call(&mut self, request: &str) -> serde_json::Value {
        {
            let stdin = self.child.stdin.as_mut().expect("stdin");
            writeln!(stdin, "{request}").expect("raw call frame");
            stdin.flush().expect("flush");
        }
        frame(&mut self.lines)
    }

    fn list_tools(&mut self, id: u64) -> serde_json::Value {
        {
            let stdin = self.child.stdin.as_mut().expect("stdin");
            writeln!(
                stdin,
                "{}",
                serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/list","params":{}})
            )
            .expect("tools/list frame");
            stdin.flush().expect("flush");
        }
        let response = frame(&mut self.lines);
        assert_eq!(response["id"], id);
        response
    }

    fn finish(mut self) -> bool {
        drop(self.child.stdin.take());
        self.child.wait().expect("wait").success()
    }
}

fn mcp_value_field<'a>(value: &'a mneme_core::Value, name: &str) -> &'a mneme_core::Value {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .expect("required MCP result field")
}

fn mcp_scope_text(value: &mneme_core::Value) -> String {
    let fields = value.as_record().expect("scope record").fields();
    format!(
        "{}:{}",
        fields[0].as_symbol().expect("scope class").as_str(),
        fields[1].as_string().expect("scope local")
    )
}

fn mcp_identifier_text(value: &mneme_core::Value) -> String {
    value.as_record().expect("identifier record").fields()[0]
        .as_string()
        .expect("identifier text")
        .to_owned()
}

fn mcp_symbol_text(value: &mneme_core::Value) -> String {
    value.as_symbol().expect("symbol").as_str().to_owned()
}

fn mcp_command_parts(document: &serde_json::Value) -> (String, String, mneme_core::Value) {
    let text = serde_json::to_string(document).expect("command JSON");
    let command = mneme_core::decode_document(&text).expect("tagged command");
    let operation = mcp_symbol_text(mcp_value_field(&command, "operation"));
    let request_id = mcp_value_field(&command, "request-id")
        .as_string()
        .expect("request id")
        .to_owned();
    let payload = mcp_value_field(&command, "payload").clone();
    (operation, request_id, payload)
}

/// Convert a known-good generic command into the ergonomic typed-tool shape.
/// Tagged record contents remain tagged, never flattened through JSON scalars.
fn typed_arguments(document: &serde_json::Value) -> serde_json::Value {
    let (operation, request_id, payload) = mcp_command_parts(document);
    let mut output = serde_json::Map::from_iter([
        ("contract_version".to_owned(), serde_json::json!(1)),
        (
            "request_id".to_owned(),
            serde_json::Value::String(request_id),
        ),
    ]);
    match operation.as_str() {
        "record" => add_record_arguments(&payload, &mut output),
        "accept" => add_accept_arguments(&payload, &mut output),
        "recall" => add_recall_arguments(&payload, &mut output),
        "explain" => add_explain_arguments(&payload, &mut output),
        "revise" => add_revise_arguments(&payload, &mut output),
        "resume" => add_resume_arguments(&payload, &mut output),
        "proposal.inspect" => add_proposal_inspect_arguments(&payload, &mut output),
        "forget" => add_forget_arguments(&payload, &mut output),
        other => {
            output.insert(
                "unsupported_operation".to_owned(),
                serde_json::Value::String(other.to_owned()),
            );
        }
    }
    serde_json::Value::Object(output)
}

fn add_record_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "base_revision", "base-revision");
    add_required_string_argument(payload, output, "idempotency_key", "idempotency-key");
    let records = mcp_value_field(payload, "records")
        .as_sequence()
        .expect("records sequence")
        .iter()
        .map(mneme_core::encode_value)
        .collect();
    add_typed_argument(output, "records", serde_json::Value::Array(records));
    if let Some(sources) = payload
        .as_dictionary()
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("sources")))
    {
        let sources = sources
            .as_sequence()
            .expect("sources sequence")
            .iter()
            .map(|source| {
                serde_json::json!({
                    "bytes": mneme_core::encode_value(mcp_value_field(source, "bytes")),
                    "media_type": mcp_value_field(source, "media-type")
                        .as_string().expect("media type")
                })
            })
            .collect();
        add_typed_argument(output, "sources", serde_json::Value::Array(sources));
    }
}

fn add_accept_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "base_revision", "base-revision");
    add_required_string_argument(payload, output, "idempotency_key", "idempotency-key");
    add_identifier_argument(payload, output, "assertion", "assertion");
    add_identifier_argument(payload, output, "decision", "decision");
    add_identifier_argument(payload, output, "decision_revision", "decision-revision");
    add_identifier_argument(payload, output, "accepted_revision", "accepted-revision");
    add_required_string_argument(payload, output, "policy", "policy");
    add_required_string_argument(payload, output, "rationale", "rationale");
}

fn add_recall_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    if let Some(value) = payload
        .as_dictionary()
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("revision")))
    {
        add_typed_argument(
            output,
            "revision",
            serde_json::Value::String(mcp_identifier_text(value)),
        );
    }
    add_required_string_argument(payload, output, "query", "query");
    add_required_string_argument(payload, output, "at", "at");
    add_recall_modes(payload, output);
    add_recall_flags(payload, output);
    add_recall_budgets(payload, output);
}

fn add_recall_modes(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    for (source, target) in [("temporal", "temporal"), ("modes", "modes")] {
        if let Some(value) = payload
            .as_dictionary()
            .and_then(|fields| fields.get(&mneme_core::Value::symbol(source)))
        {
            let converted = if source == "temporal" {
                serde_json::Value::String(mcp_symbol_text(value))
            } else {
                serde_json::Value::Array(
                    value
                        .as_sequence()
                        .expect("modes")
                        .iter()
                        .map(|mode| serde_json::Value::String(mcp_symbol_text(mode)))
                        .collect(),
                )
            };
            add_typed_argument(output, target, converted);
        }
    }
}

fn add_recall_flags(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    for (source, target) in [
        ("allow-stale", "allow_stale"),
        ("allow-fallback", "allow_fallback"),
        ("allow-partial", "allow_partial"),
        ("include-disputed", "include_disputed"),
        ("include-hypothetical", "include_hypothetical"),
    ] {
        if let Some(value) = payload
            .as_dictionary()
            .and_then(|fields| fields.get(&mneme_core::Value::symbol(source)))
        {
            add_typed_argument(
                output,
                target,
                serde_json::Value::Bool(value.as_boolean().expect("boolean")),
            );
        }
    }
}

fn add_recall_budgets(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    for (source, target) in [
        ("max-items", "max_items"),
        ("max-context-bytes", "max_context_bytes"),
        ("max-quote-bytes", "max_quote_bytes"),
        ("max-time-ms", "max_time_ms"),
    ] {
        if let Some(value) = payload
            .as_dictionary()
            .and_then(|fields| fields.get(&mneme_core::Value::symbol(source)))
        {
            add_typed_argument(
                output,
                target,
                serde_json::Value::String(value.as_integer().expect("integer").to_string()),
            );
        }
    }
}

fn add_explain_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "assertion", "assertion");
    for (source, target) in [
        ("max-nodes", "max_nodes"),
        ("max-excerpt-bytes", "max_excerpt_bytes"),
    ] {
        if let Some(value) = payload
            .as_dictionary()
            .and_then(|fields| fields.get(&mneme_core::Value::symbol(source)))
        {
            add_typed_argument(
                output,
                target,
                serde_json::Value::String(value.as_integer().expect("integer").to_string()),
            );
        }
    }
}

fn add_revise_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "base_revision", "base-revision");
    add_required_string_argument(payload, output, "idempotency_key", "idempotency-key");
    add_identifier_argument(payload, output, "assertion", "assertion");
    add_typed_argument(
        output,
        "action",
        serde_json::Value::String(mcp_symbol_text(mcp_value_field(payload, "action"))),
    );
    add_required_string_argument(payload, output, "rationale", "rationale");
    add_identifier_argument(payload, output, "decision", "decision");
    add_identifier_argument(payload, output, "decision_revision", "decision-revision");
    add_identifier_argument(payload, output, "revised_revision", "revised-revision");
    if let Some(value) = payload
        .as_dictionary()
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("superseded-by")))
    {
        add_typed_argument(
            output,
            "superseded_by",
            serde_json::Value::String(mcp_identifier_text(value)),
        );
    }
}

fn add_resume_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "checkpoint", "checkpoint");
}

fn add_proposal_inspect_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "assertion", "assertion");
}

fn add_forget_arguments(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_scope_argument(payload, output);
    add_identifier_argument(payload, output, "base_revision", "base-revision");
    add_required_string_argument(payload, output, "idempotency_key", "idempotency-key");
    let selector = mcp_value_field(payload, "selector");
    let kind = mcp_symbol_text(mcp_value_field(selector, "kind"));
    let target = mcp_value_field(selector, "target");
    let target = if kind == "digest" {
        mneme_core::encode_value(target)
    } else {
        serde_json::Value::String(mcp_identifier_text(target))
    };
    let mut typed_selector = serde_json::Map::from_iter([
        ("kind".to_owned(), serde_json::Value::String(kind)),
        ("target".to_owned(), target),
    ]);
    if let Some(value) = selector
        .as_dictionary()
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("revision")))
    {
        typed_selector.insert(
            "revision".to_owned(),
            serde_json::Value::String(mcp_identifier_text(value)),
        );
    }
    add_typed_argument(
        output,
        "selector",
        serde_json::Value::Object(typed_selector),
    );
    if let Some(value) = payload
        .as_dictionary()
        .and_then(|fields| fields.get(&mneme_core::Value::symbol("effective")))
    {
        add_typed_argument(
            output,
            "effective",
            serde_json::Value::String(value.as_string().expect("effective").to_owned()),
        );
    }
}

fn add_scope_argument(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
) {
    add_typed_argument(
        output,
        "scope",
        serde_json::Value::String(mcp_scope_text(mcp_value_field(payload, "scope"))),
    );
}

fn add_identifier_argument(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
    target: &str,
    source: &str,
) {
    add_typed_argument(
        output,
        target,
        serde_json::Value::String(mcp_identifier_text(mcp_value_field(payload, source))),
    );
}

fn add_required_string_argument(
    payload: &mneme_core::Value,
    output: &mut serde_json::Map<String, serde_json::Value>,
    target: &str,
    source: &str,
) {
    add_typed_argument(
        output,
        target,
        serde_json::Value::String(
            mcp_value_field(payload, source)
                .as_string()
                .expect(source)
                .to_owned(),
        ),
    );
}

fn add_typed_argument(
    output: &mut serde_json::Map<String, serde_json::Value>,
    name: &str,
    value: serde_json::Value,
) {
    output.insert(name.to_owned(), value);
}

fn typed_result(frame: &serde_json::Value) -> mneme_core::Value {
    let text = tool_text(frame);
    mneme_core::decode_document(&text).expect("typed MCP result document")
}

fn api_error_code(value: &mneme_core::Value) -> String {
    mcp_value_field(mcp_value_field(value, "error"), "code")
        .as_symbol()
        .expect("error code")
        .as_str()
        .to_owned()
}

fn assertion_lifecycle(value: &mneme_core::Value) -> String {
    mcp_value_field(mcp_value_field(value, "data"), "lifecycle")
        .as_symbol()
        .expect("assertion lifecycle")
        .as_str()
        .to_owned()
}

fn assert_typed_tool_discovery(session: &mut Session) {
    let listing = session.list_tools(101);
    let tools = listing["result"]["tools"].as_array().expect("tool list");
    assert_advertised_tool_names(tools);
    assert_typed_schema_contracts(tools);
    assert_typed_recall_schema(tools);
    assert_typed_record_schema(tools);
}

fn assert_advertised_tool_names(tools: &[serde_json::Value]) {
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(
        names.len(),
        44,
        "generic/image/capability plus forty-one typed/domain/epistemic/branch/playbook/watch/scope-policy/reasoning tools"
    );
    for name in [
        "mneme_command",
        "mneme_image",
        "mneme_capabilities",
        "mneme_recall",
        "mneme_explain",
        "mneme_resume",
        "mneme_proposal_inspect",
        "mneme_record",
        "mneme_accept",
        "mneme_revise",
        "mneme_forget",
        "mneme_direction_context",
        "mneme_datalog_repl",
        "mneme_workspace_query",
        "mneme_propose_consolidation",
        "mneme_review_consolidation",
        "mneme_entity_find",
        "mneme_document_list",
        "mneme_check_dsl",
        "mneme_bitemporal_diff",
        "mneme_branch_create",
        "mneme_branch_list",
        "mneme_branch_diff",
        "mneme_branch_merge",
        "mneme_branch_abort",
        "mneme_playbook_create",
        "mneme_playbook_list",
        "mneme_playbook_inspect",
        "mneme_playbook_reverify",
        "mneme_watch_poll",
        "mneme_scope_tier",
        "mneme_promote_claim",
        "mneme_compile_context",
        "mneme_blast_radius",
        "mneme_query_datalog",
        "mneme_reason_prolog",
        "mneme_lineage",
        "mneme_calibration",
        "mneme_regime_status",
        "mneme_check_bounds",
        "mneme_plan_experiments",
        "mneme_causal_audit",
        "mneme_decompose_disagreement",
        "mneme_audit_warrant",
    ] {
        assert!(names.contains(&name), "missing advertised tool {name}");
    }
    assert!(!names.contains(&"mneme_reason"));
}

fn assert_typed_schema_contracts(tools: &[serde_json::Value]) {
    for name in [
        "mneme_recall",
        "mneme_explain",
        "mneme_resume",
        "mneme_proposal_inspect",
        "mneme_record",
        "mneme_accept",
        "mneme_revise",
        "mneme_forget",
        "mneme_workspace_query",
        "mneme_propose_consolidation",
        "mneme_review_consolidation",
        "mneme_entity_find",
        "mneme_document_list",
        "mneme_branch_create",
        "mneme_branch_list",
        "mneme_branch_diff",
        "mneme_branch_merge",
        "mneme_branch_abort",
        "mneme_playbook_create",
        "mneme_playbook_list",
        "mneme_playbook_inspect",
        "mneme_playbook_reverify",
        "mneme_watch_poll",
        "mneme_scope_tier",
        "mneme_promote_claim",
    ] {
        let tool = typed_tool_schema(tools, name);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        let required = tool["inputSchema"]["required"]
            .as_array()
            .expect("required fields");
        assert!(required.iter().any(|field| field == "contract_version"));
        assert!(required.iter().any(|field| field == "request_id"));
        assert!(
            tool["inputSchema"]["properties"]["contract_version"]["description"]
                .as_str()
                .expect("version description")
                .contains("Version 1 is supported")
        );
    }
}

fn typed_tool_schema<'a>(tools: &'a [serde_json::Value], name: &str) -> &'a serde_json::Value {
    tools
        .iter()
        .find(|tool| tool["name"] == name)
        .expect("typed tool schema")
}

fn assert_typed_recall_schema(tools: &[serde_json::Value]) {
    let recall_schema = typed_tool_schema(tools, "mneme_recall");
    let modes = recall_schema["inputSchema"]["properties"]["modes"]["items"]["enum"]
        .as_array()
        .expect("supported typed recall modes");
    for mode in ["lexical", "vector", "semantic"] {
        assert!(modes.iter().any(|entry| entry == mode));
    }
    assert!(!modes.iter().any(|mode| mode == "structured"));
}

fn assert_typed_record_schema(tools: &[serde_json::Value]) {
    let record_schema = typed_tool_schema(tools, "mneme_record");
    assert!(
        record_schema["inputSchema"]["$defs"]["value"]["oneOf"]
            .as_array()
            .expect("recursive tagged-value schema")
            .len()
            >= 10
    );
    assert_eq!(
        record_schema["inputSchema"]["$defs"]["int"]["properties"]["v"]["pattern"],
        "^(0|-?[1-9][0-9]*)$"
    );
    assert_eq!(
        record_schema["inputSchema"]["$defs"]["bytes"]["properties"]["v"]["contentEncoding"],
        "base64"
    );
}

fn assert_typed_read_transport_parity(
    environment: &Environment,
    session: &mut Session,
    revision: mneme_core::WorkspaceRevisionId,
) {
    let requests = [
        ("mneme_recall", budgeted_recall_command(revision)),
        (
            "mneme_explain",
            explain_command(mneme_core::fixtures::assertion_id()),
        ),
        (
            "mneme_resume",
            resume_command(mneme_core::RecordId::from_bytes([0xc1; 16])),
        ),
        (
            "mneme_proposal_inspect",
            proposal_inspect_command(mneme_core::fixtures::assertion_id()),
        ),
    ];
    for (index, (tool, document)) in requests.iter().enumerate() {
        let direct = environment.api_execute(document);
        assert!(direct.ok, "direct {tool} failed: {:?}", direct.value);
        let (_, cli, _) = environment.execute(document);
        let generic = session.command(110 + index as u64, document);
        let typed = session.call(120 + index as u64, tool, typed_arguments(document));
        assert_eq!(typed["result"]["isError"], false, "{typed}");
        assert_eq!(direct.value, cli, "CLI parity for {tool}");
        assert_eq!(
            direct.value,
            mneme_core::decode_document(&generic).expect("generic MCP")
        );
        assert_eq!(
            direct.value,
            typed_result(&typed),
            "typed parity for {tool}"
        );
    }
}

fn assert_typed_semantic_recall(
    environment: &Environment,
    session: &mut Session,
    revision: mneme_core::WorkspaceRevisionId,
) {
    let semantic = semantic_recall_command(revision, true);
    let direct = environment.api_execute(&semantic);
    let capabilities = session.call(126, "mneme_capabilities", serde_json::json!({}));
    assert_eq!(capabilities["result"]["isError"], false);
    let capability_value = typed_result(&capabilities);
    let unavailable_modes = mcp_value_field(
        mcp_value_field(&capability_value, "data"),
        "unavailable-modes",
    )
    .as_sequence()
    .expect("unavailable capability modes");
    assert!(unavailable_modes.iter().any(|mode| {
        mode.as_symbol()
            .is_some_and(|mode| mode.as_str() == "semantic")
    }));

    // A fallback recall is a partial (non-ok) result, so the generic transport
    // must flag it exactly as the direct API does rather than as success.
    let generic_response = session.call(
        124,
        "mneme_command",
        serde_json::json!({"document": semantic}),
    );
    assert_eq!(generic_response["result"]["isError"], !direct.ok);
    let generic = tool_text(&generic_response);
    let typed = session.call(125, "mneme_recall", typed_arguments(&semantic));
    assert_eq!(typed["result"]["isError"], !direct.ok);
    assert_eq!(
        direct.value,
        mneme_core::decode_document(&generic).expect("generic semantic recall")
    );
    assert_eq!(direct.value, typed_result(&typed));
    assert_semantic_fallback_modes(&direct.value);

    let no_fallback = semantic_recall_command(revision, false);
    let refusal = environment.api_execute(&no_fallback);
    assert!(
        !refusal.ok,
        "semantic must not silently fall back when disabled"
    );
    let typed_refusal = session.call(127, "mneme_recall", typed_arguments(&no_fallback));
    assert_eq!(typed_refusal["result"]["isError"], true);
    assert_eq!(typed_result(&typed_refusal), refusal.value);
    assert_eq!(api_error_code(&typed_result(&typed_refusal)), "unavailable");
}

fn assert_semantic_fallback_modes(value: &mneme_core::Value) {
    let modes = mcp_value_field(value, "data")
        .as_dictionary()
        .and_then(|data| data.get(&mneme_core::Value::symbol("modes")))
        .and_then(mneme_core::Value::as_sequence)
        .expect("semantic recall mode reports");
    let semantic_mode = modes
        .iter()
        .find(|report| {
            mcp_value_field(report, "mode")
                .as_symbol()
                .is_some_and(|mode| mode.as_str() == "semantic")
        })
        .expect("semantic mode report");
    assert_eq!(
        mcp_value_field(semantic_mode, "status")
            .as_symbol()
            .map(mneme_core::Symbol::as_str),
        Some("unavailable"),
        "an unconfigured semantic backend must stay explicitly unavailable"
    );
    let lexical_fallback = modes
        .iter()
        .find(|report| {
            mcp_value_field(report, "mode")
                .as_symbol()
                .is_some_and(|mode| mode.as_str() == "lexical")
        })
        .expect("lexical fallback report");
    assert_eq!(
        mcp_value_field(lexical_fallback, "status")
            .as_symbol()
            .map(mneme_core::Symbol::as_str),
        Some("used"),
        "enabled fallback must be visible as lexical execution"
    );
}

#[test]
fn typed_mcp_read_tools_are_advertised_and_match_all_transports() {
    let environment = Environment::new();
    let initial = environment.revision();
    let recorded = environment.api_execute(&record_command(initial));
    assert!(recorded.ok, "{:?}", recorded.value);
    let accepted = environment.api_execute(&accept_command(response_revision(&recorded.value)));
    assert!(accepted.ok, "{:?}", accepted.value);
    let accepted_revision = response_revision(&accepted.value);
    let checkpoint = environment.api_execute(&checkpoint_command(accepted_revision));
    assert!(checkpoint.ok, "{:?}", checkpoint.value);
    let stable_revision = environment.revision();

    let mut session = Session::start(&environment);
    assert_typed_tool_discovery(&mut session);
    // Recall without allow-stale must name the current head, which the
    // checkpoint commit advanced past the acceptance revision.
    assert_typed_read_transport_parity(&environment, &mut session, stable_revision);
    assert_typed_semantic_recall(&environment, &mut session, stable_revision);
    assert_eq!(
        environment.revision(),
        stable_revision,
        "read tools mutated the workspace"
    );
    assert!(session.finish());
}

fn exact_record_request(
    base: mneme_core::WorkspaceRevisionId,
) -> (
    serde_json::Value,
    Vec<mneme_core::RecordEnvelope>,
    mneme_core::Value,
) {
    let mut records = mneme_core::fixtures::fixture_batch();
    let entity = records
        .iter_mut()
        .find(|record| record.kind == mneme_core::RecordKind::Entity)
        .expect("fixture entity");
    let large = mneme_core::decode_value(
        &serde_json::json!({
            "t": "int",
            "v": "900719925474099312345678901234567890123456789"
        }),
        &mneme_core::Path::root(),
    )
    .expect("exact arbitrary-precision integer");
    let properties = mneme_core::Value::dictionary([
        (mneme_core::Value::symbol("large"), large.clone()),
        (
            mneme_core::Value::string("large"),
            mneme_core::Value::bytes(vec![0, 1, 127, 128, 254, 255]),
        ),
        (
            mneme_core::Value::symbol("set"),
            mneme_core::Value::set([
                mneme_core::Value::symbol("same"),
                mneme_core::Value::string("same"),
            ]),
        ),
        (
            mneme_core::Value::symbol("same"),
            mneme_core::Value::symbol("same"),
        ),
        (
            mneme_core::Value::string("same"),
            mneme_core::Value::string("same"),
        ),
    ]);
    let _ = entity
        .payload
        .insert(mneme_core::Symbol::from("properties"), properties);
    (
        record_command_with_records(base, "typed-exact", records.clone()),
        records,
        large,
    )
}

fn assert_exact_record_replay(
    environment: &Environment,
    session: &mut Session,
    record: &serde_json::Value,
    exact_large_integer: &mneme_core::Value,
) -> mneme_core::WorkspaceRevisionId {
    let direct = environment.api_execute(record);
    assert!(direct.ok, "{:?}", direct.value);
    let revision = response_revision(&direct.value);
    let args = typed_arguments(record);
    let typed = session.call(201, "mneme_record", args.clone());
    assert_eq!(typed["result"]["isError"], false, "{typed}");
    assert_eq!(typed_result(&typed), direct.value);

    let stored_entity = environment
        .snapshot()
        .records
        .into_iter()
        .find(|stored| stored.kind == mneme_core::RecordKind::Entity)
        .expect("stored exact-value entity");
    let properties = stored_entity
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .expect("stored properties");
    assert_eq!(
        properties.get(&mneme_core::Value::symbol("large")),
        Some(exact_large_integer)
    );
    assert_eq!(
        properties.get(&mneme_core::Value::string("large")),
        Some(&mneme_core::Value::bytes(vec![0, 1, 127, 128, 254, 255]))
    );
    assert_eq!(
        properties.get(&mneme_core::Value::symbol("set")),
        Some(&mneme_core::Value::set([
            mneme_core::Value::symbol("same"),
            mneme_core::Value::string("same"),
        ]))
    );
    assert_eq!(
        properties.get(&mneme_core::Value::symbol("same")),
        Some(&mneme_core::Value::symbol("same"))
    );
    assert_eq!(
        properties.get(&mneme_core::Value::string("same")),
        Some(&mneme_core::Value::string("same"))
    );

    let replay = session.call(202, "mneme_record", args);
    assert_eq!(
        typed_result(&replay),
        direct.value,
        "record replay changed outcome"
    );
    assert_eq!(
        environment.revision(),
        revision,
        "record replay committed twice"
    );
    revision
}

struct TypedRecordConflict<'a> {
    environment: &'a Environment,
    session: &'a mut Session,
    initial: mneme_core::WorkspaceRevisionId,
    record: &'a serde_json::Value,
    records: Vec<mneme_core::RecordEnvelope>,
    revision: mneme_core::WorkspaceRevisionId,
}

fn assert_typed_record_conflicts(input: TypedRecordConflict<'_>) {
    let TypedRecordConflict {
        environment,
        session,
        initial,
        record,
        records,
        revision,
    } = input;
    let inspect = proposal_inspect_command(mneme_core::fixtures::assertion_id());
    let proposed = session.call(203, "mneme_proposal_inspect", typed_arguments(&inspect));
    assert_eq!(
        typed_result(&proposed),
        environment.api_execute(&inspect).value
    );
    assert_eq!(assertion_lifecycle(&typed_result(&proposed)), "proposed");
    assert_eq!(
        environment.revision(),
        revision,
        "inspection changed the revision"
    );

    let mut changed_records = records;
    let changed_entity = changed_records
        .iter_mut()
        .find(|record| record.kind == mneme_core::RecordKind::Entity)
        .expect("fixture entity");
    let _ = changed_entity.payload.insert(
        mneme_core::Symbol::from("label"),
        mneme_core::Value::string("different label"),
    );
    let changed = record_command_with_records(initial, "typed-exact", changed_records);
    let result = session.call(204, "mneme_record", typed_arguments(&changed));
    assert_eq!(result["result"]["isError"], true);
    assert_eq!(api_error_code(&typed_result(&result)), "conflict");

    let mut stale_args = typed_arguments(record);
    stale_args["request_id"] = serde_json::json!("stale-record");
    stale_args["idempotency_key"] = serde_json::json!("fresh-stale-key");
    let stale = session.call(205, "mneme_record", stale_args);
    assert_eq!(stale["result"]["isError"], true);
    assert_eq!(api_error_code(&typed_result(&stale)), "conflict");
}

fn assert_typed_accept_and_revise(
    environment: &Environment,
    session: &mut Session,
    record_revision: mneme_core::WorkspaceRevisionId,
) -> (
    mneme_core::WorkspaceRevisionId,
    mneme_core::WorkspaceRevisionId,
) {
    let inspect = proposal_inspect_command(mneme_core::fixtures::assertion_id());
    let accept = accept_command(record_revision);
    let direct_accept = environment.api_execute(&accept);
    assert!(direct_accept.ok, "{:?}", direct_accept.value);
    let accept_args = typed_arguments(&accept);
    let typed_accept = session.call(206, "mneme_accept", accept_args.clone());
    assert_eq!(typed_accept["result"]["isError"], false, "{typed_accept}");
    assert_eq!(typed_result(&typed_accept), direct_accept.value);
    let mut changed_accept = accept_args;
    changed_accept["rationale"] = serde_json::json!("different decision text");
    let conflict = session.call(207, "mneme_accept", changed_accept);
    assert_eq!(conflict["result"]["isError"], true);
    assert_eq!(api_error_code(&typed_result(&conflict)), "conflict");

    let accepted_revision = response_revision(&direct_accept.value);
    let accepted = session.call(208, "mneme_proposal_inspect", typed_arguments(&inspect));
    assert_eq!(assertion_lifecycle(&typed_result(&accepted)), "accepted");
    assert_eq!(
        environment.revision(),
        accepted_revision,
        "proposal inspection committed"
    );

    let revise = revise_command(accepted_revision);
    let direct_revise = environment.api_execute(&revise);
    assert!(direct_revise.ok, "{:?}", direct_revise.value);
    let typed_revise = session.call(209, "mneme_revise", typed_arguments(&revise));
    assert_eq!(typed_revise["result"]["isError"], false, "{typed_revise}");
    assert_eq!(typed_result(&typed_revise), direct_revise.value);
    (accepted_revision, response_revision(&direct_revise.value))
}

fn assert_typed_forget_barriers(
    environment: &Environment,
    session: &mut Session,
    accepted_revision: mneme_core::WorkspaceRevisionId,
    revised_revision: mneme_core::WorkspaceRevisionId,
) {
    let forget = forget_command(revised_revision);
    let direct_forget = environment.api_execute(&forget);
    assert!(direct_forget.ok, "{:?}", direct_forget.value);
    let args = typed_arguments(&forget);
    let typed_forget = session.call(210, "mneme_forget", args.clone());
    assert_eq!(typed_forget["result"]["isError"], false, "{typed_forget}");
    assert_eq!(typed_result(&typed_forget), direct_forget.value);
    let replay = session.call(211, "mneme_forget", args);
    assert_eq!(
        typed_result(&replay),
        direct_forget.value,
        "forget replay changed receipt"
    );

    let stale_recall = recall_command(accepted_revision);
    let direct_stale = environment.api_execute(&stale_recall);
    assert!(
        !direct_stale.ok,
        "forgotten historical recall must be blocked"
    );
    let typed_stale = session.call(212, "mneme_recall", typed_arguments(&stale_recall));
    assert_eq!(typed_stale["result"]["isError"], true);
    assert_eq!(typed_result(&typed_stale), direct_stale.value);
    assert!(!mneme_core::encode_document_string(&typed_result(&typed_stale)).contains("SQLite"));

    let birch = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope");
    let foreign_recall = command(
        "recall",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), birch.to_value()),
            (
                mneme_core::Symbol::from("query"),
                mneme_core::Value::string("SQLite"),
            ),
            (
                mneme_core::Symbol::from("at"),
                mneme_core::Value::string("1970-01-01T00:00:00.000002Z"),
            ),
            (
                mneme_core::Symbol::from("temporal"),
                mneme_core::Value::symbol("current"),
            ),
            (
                mneme_core::Symbol::from("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
            ),
        ]),
    );
    let direct_foreign = environment.api_execute(&foreign_recall);
    assert!(!direct_foreign.ok);
    let typed_foreign = session.call(213, "mneme_recall", typed_arguments(&foreign_recall));
    assert_eq!(typed_foreign["result"]["isError"], true);
    assert_eq!(typed_result(&typed_foreign), direct_foreign.value);
    assert_eq!(api_error_code(&typed_result(&typed_foreign)), "denied");
}

#[test]
fn typed_mcp_mutations_preserve_exact_values_replay_conflict_and_forget() {
    let environment = Environment::new();
    let initial = environment.revision();
    let (record, records, exact_large_integer) = exact_record_request(initial);
    let mut session = Session::start(&environment);
    let record_revision =
        assert_exact_record_replay(&environment, &mut session, &record, &exact_large_integer);
    assert_typed_record_conflicts(TypedRecordConflict {
        environment: &environment,
        session: &mut session,
        initial,
        record: &record,
        records,
        revision: record_revision,
    });
    let (accepted_revision, revised_revision) =
        assert_typed_accept_and_revise(&environment, &mut session, record_revision);
    assert_typed_forget_barriers(
        &environment,
        &mut session,
        accepted_revision,
        revised_revision,
    );
    assert!(session.finish());
}

#[test]
fn typed_mcp_forget_accepts_exact_content_digest_selector() {
    let environment = Environment::new();
    let record = record_command_with_records(
        environment.revision(),
        "typed-digest-record",
        vec![
            mneme_core::fixtures::entity(),
            mneme_core::fixtures::source_revision(),
        ],
    );
    let recorded = environment.api_execute(&record);
    assert!(recorded.ok, "{:?}", recorded.value);

    let mut session = Session::start(&environment);
    let forget = digest_forget_command(response_revision(&recorded.value));
    let direct = environment.api_execute(&forget);
    assert!(direct.ok, "{:?}", direct.value);
    let typed = session.call(214, "mneme_forget", typed_arguments(&forget));
    assert_eq!(typed["result"]["isError"], false, "{typed}");
    assert_eq!(typed_result(&typed), direct.value);
    assert!(session.finish());
}

#[test]
fn typed_mcp_reports_a_host_configured_semantic_backend_and_its_failure() {
    let environment = Environment::new();
    let recorded = environment.api_execute(&record_command(environment.revision()));
    assert!(recorded.ok, "{:?}", recorded.value);
    let revision = response_revision(&recorded.value);
    // A complete, validated host profile whose worker exits without output:
    // the backend is configured (so never "unavailable"), but every call fails.
    let config = environment.session.with_extension("semantic.json");
    std::fs::write(
        &config,
        serde_json::to_vec_pretty(&serde_json::json!({
            "model": {
                "adapter_id": "contract-test-worker",
                "adapter_version": "contract-test-v1",
                "model_id": "contract-test-embedding",
                "model_revision": "contract-test-revision",
                "artifact_digest": format!("sha256:{}", "a".repeat(64)),
                "tokenizer_id": "contract-test-tokenizer",
                "tokenizer_digest": format!("sha256:{}", "b".repeat(64)),
            },
            "worker": {"executable": "/bin/sh", "args": ["-c", "exit 3"]},
            "limits": {"max_input_bytes": 65536, "max_output_bytes": 65536, "max_wall_time_ms": 5000},
            "settings": "nomic-embed-text-v1.5",
        }))
        .expect("semantic config json"),
    )
    .expect("semantic config");
    let mut session = Session::from_child(
        environment.serve_with(&["--semantic-config", config.to_str().expect("utf8 config")]),
    );

    let capabilities = session.call(401, "mneme_capabilities", serde_json::json!({}));
    assert_eq!(capabilities["result"]["isError"], false);
    let capability_value = typed_result(&capabilities);
    let capability_data = mcp_value_field(&capability_value, "data");
    let has_mode = |field: &str| {
        mcp_value_field(capability_data, field)
            .as_sequence()
            .expect("capability mode list")
            .iter()
            .any(|mode| {
                mode.as_symbol()
                    .is_some_and(|mode| mode.as_str() == "semantic")
            })
    };
    assert!(
        has_mode("recall-modes"),
        "a configured backend is advertised"
    );
    assert!(!has_mode("unavailable-modes"));

    let typed = session.call(
        402,
        "mneme_recall",
        typed_arguments(&semantic_recall_command(revision, true)),
    );
    let value = typed_result(&typed);
    let modes = mcp_value_field(&value, "data")
        .as_dictionary()
        .and_then(|data| data.get(&mneme_core::Value::symbol("modes")))
        .and_then(mneme_core::Value::as_sequence)
        .expect("semantic recall mode reports");
    let status_of = |wanted: &str| {
        modes
            .iter()
            .find(|report| {
                mcp_value_field(report, "mode")
                    .as_symbol()
                    .is_some_and(|mode| mode.as_str() == wanted)
            })
            .and_then(|report| mcp_value_field(report, "status").as_symbol())
            .map(|status| status.as_str().to_owned())
    };
    assert_eq!(status_of("semantic").as_deref(), Some("failed"));
    assert_eq!(status_of("lexical").as_deref(), Some("used"));
    assert_eq!(
        typed["result"]["isError"], true,
        "a failed semantic leg is not a complete answer"
    );
    assert_eq!(
        environment.revision(),
        revision,
        "semantic recall mutated the workspace"
    );
    assert!(session.finish());
}

#[test]
fn typed_mcp_invalid_versions_fields_and_tags_are_structured() {
    let environment = Environment::new();
    let base = environment.revision();
    let recall = recall_command(base);
    let mut session = Session::start(&environment);

    let mut unsupported_version = typed_arguments(&recall);
    unsupported_version["contract_version"] = serde_json::json!(9);
    unsupported_version["future_argument"] = serde_json::json!(true);
    let unsupported = session.call(301, "mneme_recall", unsupported_version);
    assert_eq!(unsupported["result"]["isError"], true);
    let unsupported_value = typed_result(&unsupported);
    assert_eq!(api_error_code(&unsupported_value), "unsupported-version");
    let unsupported_diagnostic =
        &mcp_value_field(mcp_value_field(&unsupported_value, "error"), "diagnostics")
            .as_sequence()
            .expect("diagnostics")[0];
    assert_eq!(
        mcp_value_field(unsupported_diagnostic, "path").as_string(),
        Some("$[\"contract_version\"]")
    );

    let mut unsupported_field = typed_arguments(&recall);
    unsupported_field["structured"] = serde_json::json!({"bundle": {}});
    let field = session.call(302, "mneme_recall", unsupported_field);
    assert_eq!(field["result"]["isError"], true);
    let field_value = typed_result(&field);
    assert_eq!(api_error_code(&field_value), "invalid-input");
    let field_diagnostic = &mcp_value_field(mcp_value_field(&field_value, "error"), "diagnostics")
        .as_sequence()
        .expect("diagnostics")[0];
    assert_eq!(
        mcp_value_field(field_diagnostic, "path").as_string(),
        Some("$[\"structured\"]")
    );

    let mut unsupported_mode = typed_arguments(&recall);
    unsupported_mode["modes"] = serde_json::json!(["structured"]);
    let mode = session.call(303, "mneme_recall", unsupported_mode);
    assert_eq!(mode["result"]["isError"], true);
    let mode_value = typed_result(&mode);
    assert_eq!(api_error_code(&mode_value), "invalid-input");
    let mode_diagnostic = &mcp_value_field(mcp_value_field(&mode_value, "error"), "diagnostics")
        .as_sequence()
        .expect("diagnostics")[0];
    assert_eq!(
        mcp_value_field(mode_diagnostic, "path").as_string(),
        Some("$[\"modes\"][0]")
    );

    let malformed_record = record_command(base);
    let mut malformed_args = typed_arguments(&malformed_record);
    malformed_args["records"][0]["t"] = serde_json::json!("future-value-kind");
    let malformed = session.call(304, "mneme_record", malformed_args);
    assert_eq!(malformed["result"]["isError"], true);
    assert_eq!(
        api_error_code(&typed_result(&malformed)),
        "unsupported-version"
    );

    let duplicate = session.raw_call(
        r#"{"jsonrpc":"2.0","id":305,"method":"tools/call","params":{"name":"mneme_recall","arguments":{"contract_version":1,"contract_version":1,"request_id":"duplicate","scope":"project:cedar","query":"SQLite","at":"1970-01-01T00:00:00.000002Z"}}}"#,
    );
    assert_eq!(duplicate["id"], 305);
    assert_eq!(duplicate["result"]["isError"], true);
    assert_eq!(api_error_code(&typed_result(&duplicate)), "invalid-input");
    assert_eq!(
        environment.revision(),
        base,
        "invalid typed calls mutated the workspace"
    );
    assert!(session.finish());
}

#[test]
fn typed_mcp_keeps_the_full_command_nesting_limit() {
    for (nested_dictionaries, admitted) in [(34, true), (35, false)] {
        let environment = Environment::new();
        let base = environment.revision();
        let mut arguments = typed_arguments(&record_command(base));
        let mut records = mneme_core::fixtures::fixture_batch();
        let index = records
            .iter()
            .position(|record| record.kind == mneme_core::RecordKind::Entity)
            .expect("entity index");
        let mut nested = mneme_core::Value::string("depth-boundary");
        for _ in 0..nested_dictionaries {
            nested =
                mneme_core::Value::symbol_dictionary([(mneme_core::Symbol::from("next"), nested)]);
        }
        let properties =
            mneme_core::Value::symbol_dictionary([(mneme_core::Symbol::from("nested"), nested)]);
        let _ = records[index]
            .payload
            .insert(mneme_core::Symbol::from("properties"), properties.clone());
        arguments["records"][index] = mneme_core::encode_value(&records[index].to_value());
        let generic = record_command_with_records(base, "cli-record", records);
        assert_eq!(mneme_api::decode(&generic.to_string()).is_ok(), admitted);
        let mut session = Session::start(&environment);
        let response = session.call(401, "mneme_record", arguments);
        assert_eq!(response["result"]["isError"], !admitted, "{response}");
        if admitted {
            let stored = environment
                .snapshot()
                .records
                .into_iter()
                .find(|record| record.kind == mneme_core::RecordKind::Entity)
                .expect("stored entity");
            assert_eq!(stored.payload.get("properties"), Some(&properties));
        } else {
            assert_eq!(api_error_code(&typed_result(&response)), "invalid-input");
            assert_eq!(environment.revision(), base);
        }
        assert!(session.finish());
    }
}

#[test]
fn typed_mcp_refuses_escaped_duplicate_envelopes_before_mutation() {
    let environment = Environment::new();
    let base = environment.revision();
    let arguments = typed_arguments(&record_command(base));
    let mut alternate = arguments.clone();
    alternate["idempotency_key"] = serde_json::json!("another-command");
    let first = arguments.to_string();
    let second = alternate.to_string();
    let first_params = serde_json::json!({"name":"mneme_record","arguments":arguments}).to_string();
    let second_params =
        serde_json::json!({"name":"mneme_record","arguments":alternate}).to_string();
    let requests = [
        format!(
            r#"{{"jsonrpc":"2.0","id":402,"method":"tools/call","params":{{"name":"mneme_record","arguments":{first},"argument\u0073":{second}}}}}"#
        ),
        format!(
            r#"{{"jsonrpc":"2.0","id":403,"method":"tools/call","params":{first_params},"param\u0073":{second_params}}}"#
        ),
    ];
    let mut session = Session::start(&environment);
    for request in requests {
        let response = session.raw_call(&request);
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_eq!(api_error_code(&typed_result(&response)), "invalid-input");
        assert_eq!(environment.revision(), base);
    }
    let admitted = session.call(404, "mneme_record", typed_arguments(&record_command(base)));
    assert_eq!(admitted["result"]["isError"], false, "{admitted}");
    assert_ne!(environment.revision(), base);
    assert!(session.finish());
}

#[test]
fn mcp_calls_return_the_documents_separate_execute_invocations_return() {
    let environment = Environment::new();
    let base = environment.revision();
    let mut session = Session::start(&environment);

    let served_recorded = session.command(61, &record_command(base));
    let recorded = mneme_core::decode_document(&served_recorded).expect("served record");
    let recorded_revision = response_revision(&recorded);
    let served_accepted = session.command(62, &accept_command(recorded_revision));
    let accepted = mneme_core::decode_document(&served_accepted).expect("served accept");
    let accepted_revision = response_revision(&accepted);
    let served_recall = session.command(63, &recall_command(accepted_revision));
    assert!(session.finish());

    // Both mutating commands replay a recorded outcome before any validation,
    // so three separate processes given the same documents on the same
    // workspace must answer with the stored outcome and must not commit again.
    let (_, replayed_record, _) = environment.execute(&record_command(base));
    let (_, replayed_accept, _) = environment.execute(&accept_command(recorded_revision));
    let (_, replayed_recall, _) = environment.execute(&recall_command(accepted_revision));
    assert_eq!(
        environment.revision(),
        accepted_revision,
        "the replays must not commit a new revision"
    );
    assert!(
        served_recall.contains("SQLite"),
        "the recall must return content"
    );
    // The workspace revision, the manifest digest, the record identities and
    // the query answer are all fixed by the same commits, so the served
    // session and the replayed processes must agree byte for byte.
    for (served_text, replayed) in [
        (served_recorded, &replayed_record),
        (served_accepted, &replayed_accept),
        (served_recall, &replayed_recall),
    ] {
        assert_eq!(served_text, mneme_core::encode_document_string(replayed));
    }
}

/// Convert one fixture record into the store's draft form.
fn draft(envelope: &mneme_core::RecordEnvelope) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: envelope.schema_version,
        kind: envelope.kind,
        record_id: envelope.record_id,
        revision_id: envelope.revision_id,
        predecessor: envelope.predecessor,
        scope: envelope.scope.clone(),
        payload: envelope.payload.clone(),
    }
}

/// Leave one publication intent committed but unpublished.
///
/// This is the state a crash between the ledger commit and the working-file
/// replacement leaves behind. The store's own tests build it the same way: a
/// fault injector stops the commit at the boundary, so the interference is
/// created through the store API instead of by writing a ledger by hand.
fn interrupted_publication(root: &std::path::Path) -> usize {
    let mut workspace = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(2_000),
            )),
            faults: Box::new(mneme_store::FaultAt(mneme_store::FaultPoint::AfterCommit)),
        },
    )
    .expect("workspace");
    let source = mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec();
    let command = mneme_store::CommitCommand {
        base: workspace.current_revision().expect("genesis"),
        actor: "cli-author".to_owned(),
        scope: scope(),
        idempotency_key: "interrupted-publication".to_owned(),
        records: mneme_core::fixtures::fixture_batch()
            .iter()
            .map(draft)
            .collect(),
        source_blobs: vec![mneme_store::SourceBlobDraft::inline(
            source.clone(),
            mneme_core::Symbol::from("text/asciidoc"),
        )],
        publications: vec![mneme_store::PublicationDraft {
            path: "project.adoc".to_owned(),
            expected_previous: None,
            bytes: source,
        }],
        import_candidates: Vec::new(),
        retention: None,
    };
    let error = workspace
        .commit(command)
        .expect_err("the injected fault must stop the publication");
    assert!(matches!(
        error,
        mneme_store::Failure::InjectedFault(mneme_store::FaultPoint::AfterCommit)
    ));
    assert!(
        mneme_store::payload::read_working_file(root, "project.adoc")
            .expect("working file")
            .is_none(),
        "the interrupted commit must not have published the working file"
    );
    workspace.status().expect("status").pending_publications
}

#[test]
fn mcp_startup_recovery_completes_an_interrupted_publication() {
    let environment = Environment::new();
    let root = environment.root.clone();
    let pending = interrupted_publication(&root);
    assert_eq!(pending, 1, "one publication intent must be pending");

    let mut child = environment.serve();
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":91,"method":"tools/call","params":{
                "name":"mneme_capabilities"
            }})
        )
        .expect("capabilities call");
        stdin.flush().expect("flush");
    }
    let stdout = child.stdout.take().expect("stdout");
    let mut lines = std::io::BufReader::new(stdout).lines();
    let served = frame(&mut lines);
    assert_eq!(served["id"], 91);
    assert_eq!(served["result"]["isError"], false);
    assert!(child.wait().expect("wait").success());

    let mut stderr = child.stderr.take().expect("stderr");
    let diagnostics = std::io::read_to_string(&mut stderr).expect("stderr text");
    assert!(
        diagnostics.contains("MCP: recovery settled publication project.adoc as published"),
        "startup recovery must report the intent it completed: {diagnostics}"
    );
    assert_eq!(
        mneme_store::payload::read_working_file(&root, "project.adoc").expect("working file"),
        Some(mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec()),
        "recovery must complete the pending publication"
    );
    let reopened = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("reopened workspace");
    assert_eq!(
        reopened.status().expect("status").pending_publications,
        0,
        "no intent may stay pending after recovery"
    );
}

#[test]
fn datalog_repl_mcp_enforces_pinning_stratification_limits_and_authority() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("workspace");
    let mut workspace = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace");
    let base_rev = workspace.current_revision().expect("base");

    let e1 = mneme_core::RecordId::from_bytes([0x11; 16]);
    let e2 = mneme_core::RecordId::from_bytes([0x22; 16]);
    let e3 = mneme_core::RecordId::from_bytes([0x33; 16]);
    let rel_id = mneme_core::RecordId::from_bytes([0x44; 16]);
    let commit1 = workspace
        .commit(mneme_store::CommitCommand {
            base: base_rev,
            actor: "mcp-repl-test".to_owned(),
            scope: scope(),
            idempotency_key: "seed-repl".to_owned(),
            records: vec![
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e1,
                    revision_id: mneme_core::RevisionId::from_bytes([0x11; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("paper"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Alpha Paper"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e2,
                    revision_id: mneme_core::RevisionId::from_bytes([0x22; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("paper"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Beta Paper"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e3,
                    revision_id: mneme_core::RevisionId::from_bytes([0x33; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("concept"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Bridge Concept"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Relation,
                    record_id: rel_id,
                    revision_id: mneme_core::RevisionId::from_bytes([0x44; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("relation-type"),
                            mneme_core::Value::symbol("bridges"),
                        ),
                        (
                            mneme_core::Symbol::from("from"),
                            mneme_core::Reference::local(e1, mneme_core::RecordKind::Entity)
                                .to_value(),
                        ),
                        (
                            mneme_core::Symbol::from("to"),
                            mneme_core::Reference::local(e3, mneme_core::RecordKind::Entity)
                                .to_value(),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
            ],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit1");

    let session_path = temp.path().join("session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "mcp-repl-agent",
            "workspace_root": root,
            "scopes": ["project:cedar"]
        }))
        .expect("serialize session"),
    )
    .expect("write session");

    let child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(&session_path)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn mcp");
    let mut mcp = Session::from_child(child);

    // 1. Open pinned session.
    let open_resp = mcp.call(
        701,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "open-1",
            "scope": "project:cedar",
            "action": "open",
            "revision": commit1.revision.to_hex(),
            "limits": { "max_rules": 3 }
        }),
    );
    assert_eq!(open_resp["result"]["isError"], false, "{open_resp}");
    let open_json: serde_json::Value =
        serde_json::from_str(&tool_text(&open_resp)).expect("open json");
    let session_id = open_json["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();
    assert_eq!(
        open_json["summary"]["servedRevision"],
        commit1.revision.to_hex()
    );

    // 2. Add paper_in_class, already_bridged, and stratified negation unbridged_candidate.
    let rule1 = serde_json::json!({
        "id": "r-paper",
        "head": {
            "predicate": "paper_in_class",
            "terms": [
                { "kind": { "$symbol": "variable" }, "name": "E" },
                { "kind": { "$symbol": "variable" }, "name": "Name" }
            ]
        },
        "body": [{
            "kind": { "$symbol": "positive" },
            "atom": {
                "predicate": "entity",
                "terms": [
                    { "kind": { "$symbol": "variable" }, "name": "E" },
                    { "kind": { "$symbol": "constant" }, "value": { "$symbol": "paper" } },
                    { "kind": { "$symbol": "variable" }, "name": "Name" }
                ]
            }
        }]
    });
    let add1 = mcp.call(
        702,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-1",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": rule1
        }),
    );
    assert_eq!(add1["result"]["isError"], false, "{add1}");

    let rule2 = serde_json::json!({
        "id": "r-bridged",
        "head": {
            "predicate": "already_bridged",
            "terms": [{ "kind": { "$symbol": "variable" }, "name": "E" }]
        },
        "body": [{
            "kind": { "$symbol": "positive" },
            "atom": {
                "predicate": "relation",
                "terms": [
                    { "kind": { "$symbol": "constant" }, "value": { "$symbol": "bridges" } },
                    { "kind": { "$symbol": "variable" }, "name": "E" },
                    { "kind": { "$symbol": "variable" }, "name": "Target" }
                ]
            }
        }]
    });
    let add2 = mcp.call(
        703,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-2",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": rule2
        }),
    );
    assert_eq!(add2["result"]["isError"], false, "{add2}");
    let add2_json: serde_json::Value = serde_json::from_str(&tool_text(&add2)).expect("add2 json");
    assert_eq!(
        add2_json["summary"]["reusedPredicates"],
        serde_json::json!(["paper_in_class"])
    );

    let rule3 = serde_json::json!({
        "id": "r-unbridged",
        "head": {
            "predicate": "unbridged_candidate",
            "terms": [
                { "kind": { "$symbol": "variable" }, "name": "E" },
                { "kind": { "$symbol": "variable" }, "name": "Name" }
            ]
        },
        "body": [
            {
                "kind": { "$symbol": "positive" },
                "atom": {
                    "predicate": "paper_in_class",
                    "terms": [
                        { "kind": { "$symbol": "variable" }, "name": "E" },
                        { "kind": { "$symbol": "variable" }, "name": "Name" }
                    ]
                }
            },
            {
                "kind": { "$symbol": "negative" },
                "atom": {
                    "predicate": "already_bridged",
                    "terms": [{ "kind": { "$symbol": "variable" }, "name": "E" }]
                }
            }
        ]
    });
    let add3 = mcp.call(
        704,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-3",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": rule3
        }),
    );
    assert_eq!(add3["result"]["isError"], false, "{add3}");

    // 3. Query unbridged_candidate: only Beta Paper (e2) is unbridged.
    let query1 = mcp.call(
        705,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "query-1",
            "scope": "project:cedar",
            "action": "query_relation",
            "session_id": session_id,
            "relation": "unbridged_candidate",
            "limit": 10
        }),
    );
    assert_eq!(query1["result"]["isError"], false, "{query1}");
    let q1_json: serde_json::Value = serde_json::from_str(&tool_text(&query1)).expect("q1 json");
    assert_eq!(q1_json["result"]["rows"].as_array().expect("rows").len(), 1);
    assert_eq!(
        q1_json["result"]["rows"][0]["values"][1],
        serde_json::json!({"t": "string", "v": "Beta Paper"})
    );
    assert_eq!(q1_json["result"]["exhaustive"], true);

    // 4. Reject invalid (unsafe) rule without mutating session.
    let unsafe_rule = serde_json::json!({
        "id": "r-unsafe",
        "head": {
            "predicate": "bad_rel",
            "terms": [{ "kind": { "$symbol": "variable" }, "name": "Z" }]
        },
        "body": [{
            "kind": { "$symbol": "positive" },
            "atom": {
                "predicate": "paper_in_class",
                "terms": [
                    { "kind": { "$symbol": "variable" }, "name": "E" },
                    { "kind": { "$symbol": "variable" }, "name": "Name" }
                ]
            }
        }]
    });
    let bad_resp = mcp.call(
        706,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-bad",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": unsafe_rule
        }),
    );
    assert_eq!(bad_resp["result"]["isError"], true, "{bad_resp}");

    // 5. Enforce max_rules = 3: 4th valid rule is rejected with limit error.
    let extra_rule = serde_json::json!({
        "id": "r-extra",
        "head": {
            "predicate": "extra_rel",
            "terms": [{ "kind": { "$symbol": "variable" }, "name": "E" }]
        },
        "body": [{
            "kind": { "$symbol": "positive" },
            "atom": {
                "predicate": "paper_in_class",
                "terms": [
                    { "kind": { "$symbol": "variable" }, "name": "E" },
                    { "kind": { "$symbol": "variable" }, "name": "Name" }
                ]
            }
        }]
    });
    let limit_resp = mcp.call(
        707,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-limit",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": extra_rule
        }),
    );
    assert_eq!(limit_resp["result"]["isError"], true, "{limit_resp}");

    // 6. Retract r-unbridged cleanly, then close session.
    let retract_resp = mcp.call(
        708,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "retract-1",
            "scope": "project:cedar",
            "action": "retract_rule",
            "session_id": session_id,
            "rule_id": "r-unbridged"
        }),
    );
    assert_eq!(retract_resp["result"]["isError"], false, "{retract_resp}");

    // 7. Cross-scope access is denied.
    let denied = mcp.call(
        709,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "denied-1",
            "scope": "project:birch",
            "action": "status",
            "session_id": session_id
        }),
    );
    assert_eq!(denied["result"]["isError"], true, "{denied}");

    let close_resp = mcp.call(
        710,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "close-1",
            "scope": "project:cedar",
            "action": "close",
            "session_id": session_id
        }),
    );
    assert_eq!(close_resp["result"]["isError"], false, "{close_resp}");
    assert_eq!(
        workspace.current_revision().expect("head unchanged"),
        commit1.revision,
        "REPL must remain strictly read-only"
    );
}

#[test]
fn datalog_repl_cached_replies_follow_retention_barrier() {
    let environment = Environment::new();
    let recorded = environment.api_execute(&record_command(environment.revision()));
    assert!(recorded.ok, "{:?}", recorded.value);
    let mut mcp = Session::start(&environment);
    let mut call = |id, action: &str, fields: serde_json::Value| {
        let mut args = serde_json::json!({
            "contract_version": 1,
            "request_id": format!("retention-repl-{id}"),
            "scope": "project:cedar",
            "action": action,
        });
        if action != "open" {
            args["session_id"] = serde_json::json!("datalog-repl-1");
        }
        args.as_object_mut()
            .expect("args")
            .extend(fields.as_object().expect("fields").clone());
        mcp.call(id, "mneme_datalog_repl", args)
    };
    let opened = call(720, "open", serde_json::json!({}));
    assert_eq!(opened["result"]["isError"], false, "{opened}");
    let terms = ["Id", "Kind", "Label"].map(|name| {
        serde_json::json!({
            "kind": { "$symbol": "variable" }, "name": name
        })
    });
    let rule = serde_json::json!({
        "id": "wrap-entity-label",
        "body": [{ "kind": { "$symbol": "positive" }, "atom": {
            "predicate": "entity",
            "terms": terms
        }}],
        "actions": [{ "kind": "union_expr", "left": { "apply": "wrap", "args": [{ "var": "Label" }] },
                     "right": { "var": "Label" } }]
    });
    let added = call(721, "add_rule", serde_json::json!({"rule": rule.clone()}));
    assert_eq!(added["result"]["isError"], false, "{added}");
    let classes = call(722, "eclasses", serde_json::json!({}));
    assert_eq!(classes["result"]["isError"], false, "{classes}");
    let classes: serde_json::Value = serde_json::from_str(&tool_text(&classes)).expect("classes");
    assert!(
        classes["eclasses"]["acceptedUnions"]
            .as_u64()
            .expect("count")
            > 0
    );

    let before = environment.snapshot().eligibility_generation;
    let forgotten = environment.api_execute(&forget_command(response_revision(&recorded.value)));
    assert!(forgotten.ok, "{:?}", forgotten.value);
    assert!(environment.snapshot().eligibility_generation > before);

    for (id, action, fields) in [
        (
            723,
            "query_relation",
            serde_json::json!({"relation": "entity"}),
        ),
        (724, "eclasses", serde_json::json!({})),
        (
            725,
            "extract",
            serde_json::json!({"target": "wrap(\"sample\")"}),
        ),
        (726, "status", serde_json::json!({})),
        (727, "add_rule", serde_json::json!({"rule": rule})),
        (
            728,
            "retract_rule",
            serde_json::json!({"rule_id": "wrap-entity-label"}),
        ),
    ] {
        let reply = call(id, action, fields);
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert_eq!(api_error_code(&typed_result(&reply)), "conflict", "{reply}");
    }
    let closed = call(729, "close", serde_json::json!({}));
    assert_eq!(closed["result"]["isError"], false, "{closed}");
    assert!(mcp.finish());
}

#[test]
fn datalog_repl_mcp_advance_steps_across_commits_incrementally() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("workspace");
    let mut workspace = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace");
    let base_rev = workspace.current_revision().expect("base");

    let e1 = mneme_core::RecordId::from_bytes([0x11; 16]);
    let e2 = mneme_core::RecordId::from_bytes([0x22; 16]);
    let e3 = mneme_core::RecordId::from_bytes([0x33; 16]);
    let rel_id = mneme_core::RecordId::from_bytes([0x44; 16]);
    let rev1 = workspace
        .commit(mneme_store::CommitCommand {
            base: base_rev,
            actor: "mcp-advance-test".to_owned(),
            scope: scope(),
            idempotency_key: "seed-advance".to_owned(),
            records: vec![
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e1,
                    revision_id: mneme_core::RevisionId::from_bytes([0x11; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("paper"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Alpha Paper"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e2,
                    revision_id: mneme_core::RevisionId::from_bytes([0x22; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("paper"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Beta Paper"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e3,
                    revision_id: mneme_core::RevisionId::from_bytes([0x33; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("concept"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Concept C"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Relation,
                    record_id: rel_id,
                    revision_id: mneme_core::RevisionId::from_bytes([0x44; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("relation-type"),
                            mneme_core::Value::symbol("bridges"),
                        ),
                        (
                            mneme_core::Symbol::from("from"),
                            mneme_core::Reference::local(e1, mneme_core::RecordKind::Entity)
                                .to_value(),
                        ),
                        (
                            mneme_core::Symbol::from("to"),
                            mneme_core::Reference::local(e3, mneme_core::RecordKind::Entity)
                                .to_value(),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
            ],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit1")
        .revision;

    let session_file = temp.path().join("session.json");
    std::fs::write(
        &session_file,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "mcp-repl-agent",
            "workspace_root": root,
            "scopes": ["project:cedar"]
        }))
        .expect("serialize session"),
    )
    .expect("write session");
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(&session_file)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn mcp");
    let mut mcp = Session::from_child(child);

    let open_resp = mcp.call(
        801,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "open-adv",
            "scope": "project:cedar",
            "action": "open"
        }),
    );
    assert_eq!(open_resp["result"]["isError"], false, "{open_resp}");
    let open_json: serde_json::Value =
        serde_json::from_str(&tool_text(&open_resp)).expect("open json");
    let session_id = open_json["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();

    let paper_rule = serde_json::json!({
        "id": "r-paper",
        "head": {
            "predicate": "paper_in_class",
            "terms": [
                { "kind": { "$symbol": "variable" }, "name": "E" },
                { "kind": { "$symbol": "variable" }, "name": "Name" }
            ]
        },
        "body": [{
            "kind": { "$symbol": "positive" },
            "atom": {
                "predicate": "entity",
                "terms": [
                    { "kind": { "$symbol": "variable" }, "name": "E" },
                    { "kind": { "$symbol": "constant" }, "value": { "$symbol": "paper" } },
                    { "kind": { "$symbol": "variable" }, "name": "Name" }
                ]
            }
        }]
    });
    let add1 = mcp.call(
        802,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "add-adv-1",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": paper_rule
        }),
    );
    assert_eq!(add1["result"]["isError"], false, "{add1}");

    // Commit rev2 inserting a new paper e4 and replacing e1's label.
    let e4 = mneme_core::RecordId::from_bytes([0x55; 16]);
    let rev2 = workspace
        .commit(mneme_store::CommitCommand {
            base: rev1,
            actor: "mcp-advance-test".to_owned(),
            scope: scope(),
            idempotency_key: "commit-2".to_owned(),
            records: vec![
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e1,
                    revision_id: mneme_core::RevisionId::from_bytes([0x12; 16]),
                    predecessor: Some(mneme_core::RevisionId::from_bytes([0x11; 16])),
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("paper"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Alpha Revised"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
                mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: e4,
                    revision_id: mneme_core::RevisionId::from_bytes([0x55; 16]),
                    predecessor: None,
                    scope: scope(),
                    payload: mneme_core::Payload::new([
                        (
                            mneme_core::Symbol::from("entity-type"),
                            mneme_core::Value::symbol("paper"),
                        ),
                        (
                            mneme_core::Symbol::from("label"),
                            mneme_core::Value::string("Gamma Paper"),
                        ),
                        (
                            mneme_core::Symbol::from("properties"),
                            mneme_core::Value::dictionary([]),
                        ),
                    ]),
                },
            ],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit2")
        .revision;

    // Before advance, query_relation reports stale = true and servedRevision = rev1.
    let stale_q = mcp.call(
        803,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "q-stale",
            "scope": "project:cedar",
            "action": "query_relation",
            "session_id": session_id,
            "relation": "paper_in_class"
        }),
    );
    assert_eq!(stale_q["result"]["isError"], false, "{stale_q}");
    let stale_json: serde_json::Value =
        serde_json::from_str(&tool_text(&stale_q)).expect("stale json");
    assert_eq!(stale_json["result"]["stale"], true);
    assert_eq!(
        stale_json["result"]["rows"].as_array().expect("rows").len(),
        2
    );

    // Advance incrementally to head (rev2).
    let adv_resp = mcp.call(
        804,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "adv-1",
            "scope": "project:cedar",
            "action": "advance",
            "session_id": session_id
        }),
    );
    assert_eq!(adv_resp["result"]["isError"], false, "{adv_resp}");
    let adv_json: serde_json::Value =
        serde_json::from_str(&tool_text(&adv_resp)).expect("advance json");
    assert_eq!(adv_json["action"], "advance");
    assert_eq!(adv_json["summary"]["servedRevision"], rev2.to_hex());

    let fresh_q = mcp.call(
        805,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "q-fresh",
            "scope": "project:cedar",
            "action": "query_relation",
            "session_id": session_id,
            "relation": "paper_in_class"
        }),
    );
    assert_eq!(fresh_q["result"]["isError"], false, "{fresh_q}");
    let fresh_json: serde_json::Value =
        serde_json::from_str(&tool_text(&fresh_q)).expect("fresh json");
    assert_eq!(fresh_json["result"]["stale"], false);
    assert_eq!(fresh_json["result"]["servedRevision"], rev2.to_hex());
    let rows = fresh_json["result"]["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .any(|r| r["values"][1] == serde_json::json!({ "t": "string", "v": "Alpha Revised" }))
    );
    assert!(
        rows.iter()
            .any(|r| r["values"][1] == serde_json::json!({ "t": "string", "v": "Gamma Paper" }))
    );

    let close_resp = mcp.call(
        806,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "close-adv",
            "scope": "project:cedar",
            "action": "close",
            "session_id": session_id
        }),
    );
    assert_eq!(close_resp["result"]["isError"], false, "{close_resp}");
}

#[test]
fn mcp_datalog_repl_emits_epistemic_and_supports_explain_missing() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("workspace");
    let mut workspace = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace");
    let base = workspace.current_revision().expect("base");

    let e1 = mneme_core::RecordId::from_bytes([0x61; 16]);
    let rev = workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "mcp-epistemic-test".to_owned(),
            scope: scope(),
            idempotency_key: "mcp-epistemic-seed".to_owned(),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: e1,
                revision_id: mneme_core::RevisionId::from_bytes([0x65; 16]),
                predecessor: None,
                scope: scope(),
                payload: mneme_core::Payload::new([
                    (
                        mneme_core::Symbol::from("entity-type"),
                        mneme_core::Value::symbol("paper"),
                    ),
                    (
                        mneme_core::Symbol::from("label"),
                        mneme_core::Value::string("Epistemic Paper"),
                    ),
                    (
                        mneme_core::Symbol::from("properties"),
                        mneme_core::Value::symbol_dictionary([(
                            mneme_core::Symbol::from("status"),
                            mneme_core::Value::symbol("proposed"),
                        )]),
                    ),
                ]),
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit")
        .revision;

    let session_file = temp.path().join("session.json");
    std::fs::write(
        &session_file,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "mcp-epistemic-agent",
            "workspace_root": root,
            "scopes": ["project:cedar"]
        }))
        .expect("serialize session"),
    )
    .expect("write session");
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(&session_file)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn mcp");
    let mut mcp = Session::from_child(child);

    let open_resp = mcp.call(
        901,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-open",
            "scope": "project:cedar",
            "action": "open"
        }),
    );
    assert_eq!(open_resp["result"]["isError"], false, "{open_resp}");
    let open_json: serde_json::Value =
        serde_json::from_str(&tool_text(&open_resp)).expect("open json");
    let session_id = open_json["sessionId"]
        .as_str()
        .expect("sessionId")
        .to_owned();

    let proposed_rule = serde_json::json!({
        "id": "r-proposed-paper",
        "head": {
            "predicate": "proposed_paper",
            "terms": [
                { "kind": { "$symbol": "variable" }, "name": "E" },
                { "kind": { "$symbol": "variable" }, "name": "Label" }
            ]
        },
        "body": [{
            "kind": { "$symbol": "positive" },
            "atom": {
                "predicate": "entity",
                "terms": [
                    { "kind": { "$symbol": "variable" }, "name": "E" },
                    { "kind": { "$symbol": "constant" }, "value": { "$symbol": "paper" } },
                    { "kind": { "$symbol": "variable" }, "name": "Label" }
                ]
            }
        }]
    });
    let add_resp = mcp.call(
        902,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-add",
            "scope": "project:cedar",
            "action": "add_rule",
            "session_id": session_id,
            "rule": proposed_rule
        }),
    );
    assert_eq!(add_resp["result"]["isError"], false, "{add_resp}");

    let query_resp = mcp.call(
        903,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-query",
            "scope": "project:cedar",
            "action": "query_relation",
            "session_id": session_id,
            "relation": "proposed_paper"
        }),
    );
    assert_eq!(query_resp["result"]["isError"], false, "{query_resp}");
    let query_json: serde_json::Value =
        serde_json::from_str(&tool_text(&query_resp)).expect("query json");
    assert_eq!(query_json["result"]["servedRevision"], rev.to_hex());
    let rows = query_json["result"]["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 1, "{query_json}");
    assert_eq!(rows[0]["epistemic"], "proposed");
    assert_eq!(rows[0]["supports"][0]["epistemic"], "proposed");

    let missing_resp = mcp.call(
        904,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-why-not",
            "scope": "project:cedar",
            "action": "explain_missing",
            "session_id": session_id,
            "relation": "proposed_paper",
            "terms": [
                { "$record-id": e1.to_hex() },
                "Missing Paper"
            ]
        }),
    );
    assert_eq!(missing_resp["result"]["isError"], false, "{missing_resp}");
    let missing_json: serde_json::Value =
        serde_json::from_str(&tool_text(&missing_resp)).expect("missing json");
    assert_eq!(missing_json["action"], "explain_missing");
    assert_eq!(
        missing_json["explanation"]["status"], "missing",
        "{missing_json}"
    );
    assert_eq!(missing_json["explanation"]["servedRevision"], rev.to_hex());
    assert!(
        !missing_json["explanation"]["reasons"]
            .as_array()
            .expect("reasons")
            .is_empty()
    );

    let present_resp = mcp.call(
        905,
        "mneme_datalog_repl",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "ep-present",
            "scope": "project:cedar",
            "action": "explain_missing",
            "session_id": session_id,
            "relation": "proposed_paper",
            "terms": [
                { "$record-id": e1.to_hex() },
                "Epistemic Paper"
            ]
        }),
    );
    assert_eq!(present_resp["result"]["isError"], false, "{present_resp}");
    let present_json: serde_json::Value =
        serde_json::from_str(&tool_text(&present_resp)).expect("present json");
    assert_eq!(
        present_json["explanation"]["status"], "present",
        "{present_json}"
    );
    assert_eq!(present_json["explanation"]["presentEpistemic"], "proposed");
}

#[test]
fn mcp_domain_tools_workspace_consolidation_and_sqlite_metadata() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("workspace");
    let _workspace = mneme_store::Workspace::create(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("create workspace");

    // Seed an imported document so `mneme_document_list` returns a real indexed document.
    std::fs::create_dir_all(root.join("working")).expect("working dir");
    std::fs::write(
        root.join("working/architecture.adoc"),
        "= Architecture\n\nService alpha requires TLS 1.3.\n",
    )
    .expect("write doc");
    let import = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "document",
            "import",
            "--scope",
            "project:cedar",
            "--actor",
            "mcp-domain-seed",
            "--idempotency-key",
            "mcp-domain-doc-1",
            root.to_str().expect("root"),
            "architecture.adoc",
        ])
        .output()
        .expect("import doc");
    assert!(
        import.status.success(),
        "import failed: {}",
        String::from_utf8_lossy(&import.stderr)
    );

    let session_file = temp.path().join("session.json");
    std::fs::write(
        &session_file,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "mcp-domain-agent",
            "workspace_root": root,
            "scopes": ["project:cedar"]
        }))
        .expect("serialize session"),
    )
    .expect("write session");
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(&session_file)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn mcp");
    let mut mcp = Session::from_child(child);

    // 1. Propose provisional consolidation via MCP.
    let propose_resp = mcp.call(
        920,
        "mneme_propose_consolidation",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "gw-propose-1",
            "scope": "project:cedar",
            "at": "2026-11-26T18:00:00Z",
            "proposal": {
                "source_digest": "sha256:2222222222222222222222222222222222222222222222222222222222222222",
                "session_id": "mcp-fast-loop-1",
                "surprise_score": 0.92,
                "claim_text": "Service alpha requires TLS 1.3 on port 8443",
                "scope": "project:cedar",
                "evidence_refs": ["episode-1/step-1"],
                "subject": "service-alpha",
                "predicate": "tls-policy"
            }
        }),
    );
    assert_eq!(propose_resp["result"]["isError"], false, "{propose_resp}");
    let propose_json: serde_json::Value =
        serde_json::from_str(&tool_text(&propose_resp)).expect("propose json");
    assert_eq!(
        propose_json["receipt"]["status"], "provisional",
        "{propose_json}"
    );
    assert_eq!(propose_json["receipt"]["promoted"], false);
    let proposal_id = propose_json["receipt"]["proposal_id"]
        .as_str()
        .expect("proposal_id")
        .to_owned();

    // 2. Validate then promote via MCP `mneme_review_consolidation`.
    let validate_resp = mcp.call(
        921,
        "mneme_review_consolidation",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "gw-validate-1",
            "scope": "project:cedar",
            "proposal_id": proposal_id,
            "action": "validate",
            "at": "2026-11-26T18:01:00Z"
        }),
    );
    assert_eq!(validate_resp["result"]["isError"], false, "{validate_resp}");
    let validate_json: serde_json::Value =
        serde_json::from_str(&tool_text(&validate_resp)).expect("validate json");
    assert_eq!(
        validate_json["receipt"]["action"], "validate",
        "{validate_json}"
    );
    assert_eq!(validate_json["receipt"]["promotable"], true);

    let promote_resp = mcp.call(
        922,
        "mneme_review_consolidation",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "gw-promote-1",
            "scope": "project:cedar",
            "proposal_id": proposal_id,
            "action": "promote",
            "at": "2026-11-26T18:02:00Z"
        }),
    );
    assert_eq!(promote_resp["result"]["isError"], false, "{promote_resp}");
    let promote_json: serde_json::Value =
        serde_json::from_str(&tool_text(&promote_resp)).expect("promote json");
    assert_eq!(
        promote_json["receipt"]["action"], "promote",
        "{promote_json}"
    );
    assert_eq!(promote_json["receipt"]["lifecycle"], "accepted");

    // 3. Query Global-Workspace bundle via MCP `mneme_workspace_query`.
    let gw_query_resp = mcp.call(
        923,
        "mneme_workspace_query",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "gw-query-1",
            "scope": "project:cedar",
            "query": "TLS 1.3",
            "at": "2026-11-26T18:05:00Z",
            "max_items": 8,
            "max_bytes": 16384
        }),
    );
    assert_eq!(gw_query_resp["result"]["isError"], false, "{gw_query_resp}");
    let gw_query_json: serde_json::Value =
        serde_json::from_str(&tool_text(&gw_query_resp)).expect("gw query json");
    assert_eq!(
        gw_query_json["result"]["schema"], "mneme.global-workspace-bundle.v1",
        "{gw_query_json}"
    );
    assert!(
        gw_query_json["result"]["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|claim| claim["claim_text"]
                .as_str()
                .unwrap_or_default()
                .contains("TLS 1.3")),
        "{gw_query_json}"
    );

    // 4. Query SQLite metadata projection via MCP `mneme_entity_find` & `mneme_document_list`.
    let entity_resp = mcp.call(
        924,
        "mneme_entity_find",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "meta-ent-1",
            "scope": "project:cedar",
            "limit": 20
        }),
    );
    assert_eq!(entity_resp["result"]["isError"], false, "{entity_resp}");
    let entity_json: serde_json::Value =
        serde_json::from_str(&tool_text(&entity_resp)).expect("entity json");
    assert!(
        !entity_json["entities"]
            .as_array()
            .expect("entities")
            .is_empty(),
        "{entity_json}"
    );

    let doc_resp = mcp.call(
        925,
        "mneme_document_list",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "meta-doc-1",
            "scope": "project:cedar",
            "path": "architecture.adoc",
            "limit": 10
        }),
    );
    assert_eq!(doc_resp["result"]["isError"], false, "{doc_resp}");
    let doc_json: serde_json::Value =
        serde_json::from_str(&tool_text(&doc_resp)).expect("doc json");
    assert_eq!(
        doc_json["documents"].as_array().expect("documents").len(),
        1,
        "{doc_json}"
    );
    assert_eq!(doc_json["documents"][0]["path"], "architecture.adoc");

    // 5. Unauthorized scope is refused fail-closed.
    let denied_resp = mcp.call(
        926,
        "mneme_entity_find",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "meta-ent-denied",
            "scope": "project:other"
        }),
    );
    assert_eq!(denied_resp["result"]["isError"], true, "{denied_resp}");
}
