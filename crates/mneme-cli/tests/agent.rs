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
    let records: Vec<mneme_core::Value> = mneme_core::fixtures::fixture_batch()
        .iter()
        .map(|record| record.to_value())
        .collect();
    command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("cli-record"),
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
                mneme_core::Value::string("current"),
            ),
            (
                mneme_core::Symbol::from("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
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

    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "agent",
            "mcp",
            "--session",
            environment.session.to_str().expect("session path"),
        ])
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
