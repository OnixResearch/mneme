//! Shared core/CLI/MCP conformance suites.
#![allow(unknown_lints, module_file_count, no_unwrap)]
// documented boundary allowance
// The suite uses real workspaces and the installed CLI; failures are defects.
// test/fixture code fails by panic, not a production path
#![allow(clippy::expect_used)]

use std::io::{BufRead, Write};

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn other_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch").expect("scope")
}

fn store_text(error: mneme_store::Failure) -> String {
    error.to_string()
}

struct Harness {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: std::path::PathBuf,
}

impl Harness {
    fn new() -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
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
        .map_err(store_text)?;
        let session = temp.path().join("session.json");
        std::fs::write(
            &session,
            serde_json::to_vec(&serde_json::json!({
                "principal": "evaluation-agent",
                "workspace_root": root,
                "scopes": ["project:cedar"]
            }))
            .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        Ok(Harness {
            _temp: temp,
            root,
            session,
        })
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

    fn service(&self) -> mneme_api::ApiService {
        mneme_api::ApiService::new(mneme_api::LocalSession::load(&self.session).expect("session"))
    }

    fn setup(&self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        let service = self.service();
        let base = self.revision();
        let recorded = service.execute(&decode_direct(&record_command(base, "setup-record"))?);
        if !recorded.ok {
            return Err(format!("record failed: {:?}", recorded.value));
        }
        let base = response_revision(&recorded.value);
        let accepted = service.execute(&decode_direct(&accept_command(base))?);
        if !accepted.ok {
            return Err(format!("accept failed: {:?}", accepted.value));
        }
        Ok(response_revision(&accepted.value))
    }

    fn cli(&self, document: &serde_json::Value) -> Result<(bool, mneme_core::Value), String> {
        let path = self.session.with_extension("command.json");
        std::fs::write(
            &path,
            serde_json::to_vec(document).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let output =
            std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
                .args([
                    "agent",
                    "execute",
                    "--session",
                    self.session.to_str().expect("session"),
                    path.to_str().expect("command"),
                ])
                .output()
                .map_err(|error| error.to_string())?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let value = mneme_core::decode_document(&stdout).map_err(|error| error.to_string())?;
        Ok((output.status.success(), value))
    }

    fn cli_raw(
        &self,
        document: &serde_json::Value,
    ) -> Result<(std::process::ExitStatus, String, String), String> {
        let path = self.session.with_extension("raw-command.json");
        std::fs::write(
            &path,
            serde_json::to_vec(document).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let output =
            std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
                .args([
                    "agent",
                    "execute",
                    "--session",
                    self.session.to_str().expect("session"),
                    path.to_str().expect("command"),
                ])
                .output()
                .map_err(|error| error.to_string())?;
        Ok((
            output.status,
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }

    fn cli_args(
        &self,
        args: &[&str],
    ) -> Result<(std::process::ExitStatus, String, String), String> {
        let output =
            std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
                .args(args)
                .output()
                .map_err(|error| error.to_string())?;
        Ok((
            output.status,
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }

    fn mcp(&self, document: &serde_json::Value) -> Result<mneme_core::Value, String> {
        let mut child =
            std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
                .args([
                    "agent",
                    "mcp",
                    "--session",
                    self.session.to_str().expect("session"),
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::inherit())
                .spawn()
                .map_err(|error| error.to_string())?;
        {
            let stdin = child.stdin.as_mut().expect("stdin");
            writeln!(
                stdin,
                "{}",
                serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})
            )
            .map_err(|error| error.to_string())?;
            writeln!(
                stdin,
                "{}",
                serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                    "name":"mneme_command",
                    "arguments":{"document": document}
                }})
            )
            .map_err(|error| error.to_string())?;
            stdin.flush().map_err(|error| error.to_string())?;
        }
        let stdout = child.stdout.take().expect("stdout");
        let mut lines = std::io::BufReader::new(stdout).lines();
        let _init: serde_json::Value = serde_json::from_str(
            &lines
                .next()
                .ok_or_else(|| "missing MCP initialize".to_owned())?
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let call: serde_json::Value = serde_json::from_str(
            &lines
                .next()
                .ok_or_else(|| "missing MCP call".to_owned())?
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        child.wait().map_err(|error| error.to_string())?;
        let text = call["result"]["content"][0]["text"]
            .as_str()
            .ok_or_else(|| "missing MCP tool text".to_owned())?;
        mneme_core::decode_document(text).map_err(|error| error.to_string())
    }
}

fn command(operation: &str, payload: mneme_core::Value) -> serde_json::Value {
    command_with_version(operation, payload, 1)
}

fn command_with_version(
    operation: &str,
    payload: mneme_core::Value,
    version: i64,
) -> serde_json::Value {
    mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("format"),
            mneme_core::Value::string("mneme.agent-command"),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::integer(version),
        ),
        (
            mneme_core::Symbol::from("request-id"),
            mneme_core::Value::string(format!("eval-{operation}")),
        ),
        (
            mneme_core::Symbol::from("operation"),
            mneme_core::Value::symbol(operation),
        ),
        (mneme_core::Symbol::from("payload"), payload),
    ]))
}

fn record_command(base: mneme_core::WorkspaceRevisionId, key: &str) -> serde_json::Value {
    command("record", record_payload(base, key))
}

fn record_payload(base: mneme_core::WorkspaceRevisionId, key: &str) -> mneme_core::Value {
    let records = mneme_core::fixtures::fixture_batch()
        .iter()
        .map(mneme_core::RecordEnvelope::to_value)
        .collect::<Vec<_>>();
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
                    mneme_core::Value::bytes(mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec()),
                ),
                (
                    mneme_core::Symbol::from("media-type"),
                    mneme_core::Value::string("text/asciidoc"),
                ),
            ])]),
        ),
    ])
}

fn accept_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "accept",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope().to_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("eval-accept"),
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
                mneme_core::Value::string("evaluation acceptance"),
            ),
        ]),
    )
}

fn recall_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command("recall", recall_payload(base))
}

fn recall_payload(base: mneme_core::WorkspaceRevisionId) -> mneme_core::Value {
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
    ])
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

fn response_status(value: &mneme_core::Value) -> &str {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol("status")))
        .and_then(mneme_core::Value::as_symbol)
        .map(|symbol| symbol.as_str())
        .unwrap_or("missing")
}

fn decode_direct(document: &serde_json::Value) -> Result<mneme_api::ApiCommand, String> {
    let text = serde_json::to_string(document).map_err(|error| error.to_string())?;
    mneme_api::decode(&text).map_err(|error| error.to_string())
}

fn run_cli(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "direct-and-cli-recall-match" => {
            let harness = Harness::new()?;
            let revision = harness.setup()?;
            let document = recall_command(revision);
            let direct = harness.service().execute(&decode_direct(&document)?);
            let (success, cli) = harness.cli(&document)?;
            if !success || direct.value != cli {
                return Err("CLI and direct recall results differ".to_owned());
            }
            Ok(())
        }
        "invalid-command-is-structured" => {
            let harness = Harness::new()?;
            let base = harness.revision();
            let document = command_with_version("recall", recall_payload(base), 99);
            let (status, stdout, _stderr) = harness.cli_raw(&document)?;
            if status.code() != Some(2) {
                return Err("invalid command did not fail with exit 2".to_owned());
            }
            let value = mneme_core::decode_document(&stdout).map_err(|error| error.to_string())?;
            if response_status(&value) != "unsupported-version" {
                return Err("invalid command lacked structured compatibility error".to_owned());
            }
            if harness.revision() != base {
                return Err("invalid command mutated the workspace".to_owned());
            }
            Ok(())
        }
        "transport-check-roundtrip" => {
            let harness = Harness::new()?;
            let file = case
                .value_file
                .as_deref()
                .ok_or_else(|| "transport case missing valueFile".to_owned())?;
            let path = root.join(file);
            let (status, stdout, stderr) =
                harness.cli_args(&["transport", "check", path.to_str().expect("fixture path")])?;
            if !status.success() || !stdout.contains("canonical") {
                return Err(format!(
                    "CLI transport check failed: status={status:?} stdout={stdout:?} stderr={stderr:?}"
                ));
            }
            Ok(())
        }
        "transport-check-malformed-is-rejected" => {
            let harness = Harness::new()?;
            let file = case
                .value_file
                .as_deref()
                .ok_or_else(|| "transport case missing valueFile".to_owned())?;
            let path = root.join(file);
            let (status, stdout, stderr) =
                harness.cli_args(&["transport", "check", path.to_str().expect("fixture path")])?;
            if status.success() || (!stderr.is_empty() && stdout.contains("canonical")) {
                return Err("CLI transport accepted malformed input".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown api/cli expectation {other:?}")),
    }
}

fn run_mcp(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "mcp-command-matches-direct" => {
            let harness = Harness::new()?;
            let revision = harness.setup()?;
            let document = recall_command(revision);
            let direct = harness.service().execute(&decode_direct(&document)?);
            let mcp = harness.mcp(&document)?;
            if direct.value != mcp {
                return Err("MCP and direct recall results differ".to_owned());
            }
            Ok(())
        }
        "mcp-unsupported-tag-is-structured" => {
            let harness = Harness::new()?;
            let document = command_with_version("recall", recall_payload(harness.revision()), 99);
            let value = harness.mcp(&document)?;
            if response_status(&value) != "unsupported-version" {
                return Err("MCP unsupported version was not structured".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown api/mcp expectation {other:?}")),
    }
}

fn run_errors(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "cross-scope-denied-before-content" => {
            let harness = Harness::new()?;
            let service = harness.service();
            let command = mneme_api::ApiCommand::Record {
                request_id: "cross-scope".to_owned(),
                scope: other_scope(),
                base: harness.revision(),
                key: "cross-scope".to_owned(),
                records: mneme_core::fixtures::fixture_batch(),
                sources: vec![mneme_store::SourceBlobDraft {
                    bytes: mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
                    media_type: "text/asciidoc".into(),
                }],
            };
            let response = service.execute(&command);
            if response.ok || response_status(&response.value) != "denied" {
                return Err("cross-scope command was not denied".to_owned());
            }
            Ok(())
        }
        "idempotent-retry-and-changed-key-conflict" => {
            let harness = Harness::new()?;
            let service = harness.service();
            let base = harness.revision();
            let sources = vec![mneme_store::SourceBlobDraft {
                bytes: mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
                media_type: "text/asciidoc".into(),
            }];
            let command =
                |records: Vec<mneme_core::RecordEnvelope>| mneme_api::ApiCommand::Record {
                    request_id: "retry-key".to_owned(),
                    scope: scope(),
                    base,
                    key: "retry-key".to_owned(),
                    records,
                    sources: sources.clone(),
                };
            let first = service.execute(&command(mneme_core::fixtures::fixture_batch()));
            let retry = service.execute(&command(mneme_core::fixtures::fixture_batch()));
            if first.value != retry.value {
                return Err("idempotent retry changed its result".to_owned());
            }
            let mut changed_records = mneme_core::fixtures::fixture_batch();
            changed_records.pop();
            let conflict = service.execute(&command(changed_records));
            if conflict.ok || response_status(&conflict.value) != "conflict" {
                return Err("changed retry did not conflict".to_owned());
            }
            Ok(())
        }
        "unsupported-version-no-mutation" => {
            let harness = Harness::new()?;
            let base = harness.revision();
            let document = command_with_version("record", record_payload(base, "unsupported"), 99);
            let text = serde_json::to_string(&document).map_err(|error| error.to_string())?;
            if mneme_api::decode(&text).is_ok() {
                return Err("unsupported command version was accepted".to_owned());
            }
            if harness.revision() != base {
                return Err("version check mutated workspace".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unknown api/errors expectation {other:?}")),
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            outcomes.push(crate::suites::finish(&case, run(root, &case)));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

pub fn cli(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "api/cli", "agent-memory-api", run_cli)
}

pub fn mcp(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "api/mcp", "agent-memory-api", run_mcp)
}

pub fn errors(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "api/errors", "agent-memory-api", run_errors)
}
