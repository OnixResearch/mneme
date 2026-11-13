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
    let records: Vec<mneme_core::Value> = mneme_core::fixtures::fixture_batch()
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
        std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
            .args([
                "agent",
                "mcp",
                "--session",
                self.session.to_str().expect("session path"),
            ])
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
        let mut child = environment.serve();
        let stdout = child.stdout.take().expect("stdout");
        Session {
            child,
            lines: std::io::BufReader::new(stdout).lines(),
        }
    }

    /// Serve one `mneme_command` call and return its result document text.
    fn command(&mut self, id: u64, document: &serde_json::Value) -> String {
        {
            let stdin = self.child.stdin.as_mut().expect("stdin");
            writeln!(
                stdin,
                "{}",
                serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
                    "name":"mneme_command",
                    "arguments":{"document": document}
                }})
            )
            .expect("call frame");
            stdin.flush().expect("flush");
        }
        let response = frame(&mut self.lines);
        assert_eq!(response["id"], id);
        assert_eq!(
            response["result"]["isError"], false,
            "call {id} failed: {response}"
        );
        tool_text(&response)
    }

    fn finish(mut self) -> bool {
        drop(self.child.stdin.take());
        self.child.wait().expect("wait").success()
    }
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
        source_blobs: vec![mneme_store::SourceBlobDraft {
            bytes: source.clone(),
            media_type: mneme_core::Symbol::from("text/asciidoc"),
        }],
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
