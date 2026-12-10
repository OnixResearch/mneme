//! Shared core/CLI/MCP conformance suites.
//!
//! The CLI and MCP adapters are driven as real processes, so framing, exit
//! statuses, and protocol stdout are observed rather than assumed. Every case
//! declares its expectation in the fixture and compares it with what ran.

use std::io::Write;

fn scope_label(label: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = label
        .split_once(':')
        .ok_or_else(|| format!("scope label {label:?} must be <class>:<local>"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("scope label {label:?} names an unknown scope class"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|_| format!("scope label {label:?} has an invalid local name"))
}

fn scope() -> Result<mneme_core::ScopeId, String> {
    scope_label("project:cedar")
}

fn other_scope() -> Result<mneme_core::ScopeId, String> {
    scope_label("project:birch")
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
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
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                Box::new(mneme_store::NoFaults),
            ),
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

    fn revision(&self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        mneme_store::Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .map_err(store_text)?
        .current_revision()
        .map_err(store_text)
    }

    fn service(&self) -> Result<mneme_api::ApiService, String> {
        mneme_api::LocalSession::load(&self.session)
            .map(mneme_api::ApiService::new)
            .map_err(|error| error.to_string())
    }

    fn setup(&self) -> Result<mneme_core::WorkspaceRevisionId, String> {
        let service = self.service()?;
        let base = self.revision()?;
        let recorded = service.execute(&decode_direct(&record_command(base, "setup-record"))?);
        if !recorded.ok {
            return Err(format!(
                "the fixture record command failed: {}",
                response_error_text(&recorded.value)
            ));
        }
        let base = response_revision(&recorded.value)?;
        let accepted = service.execute(&decode_direct(&accept_command(base))?);
        if !accepted.ok {
            return Err(format!(
                "the fixture accept command failed: {}",
                response_error_text(&accepted.value)
            ));
        }
        response_revision(&accepted.value)
    }

    fn binary(&self) -> Result<std::path::PathBuf, String> {
        std::env::current_exe().map_err(|error| error.to_string())
    }

    fn agent_execute(
        &self,
        document: &serde_json::Value,
    ) -> Result<(std::process::ExitStatus, String, String), String> {
        let path = self.session.with_extension("command.json");
        std::fs::write(
            &path,
            serde_json::to_vec(document).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let output = std::process::Command::new(self.binary()?)
            .arg("agent")
            .arg("execute")
            .arg("--session")
            .arg(&self.session)
            .arg(&path)
            .output()
            .map_err(|error| error.to_string())?;
        Ok((
            output.status,
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }

    fn cli(&self, document: &serde_json::Value) -> Result<(bool, mneme_core::Value), String> {
        let (status, stdout, _stderr) = self.agent_execute(document)?;
        let value = mneme_core::decode_document(&stdout).map_err(|error| error.to_string())?;
        Ok((status.success(), value))
    }

    fn cli_args(
        &self,
        args: &[&std::ffi::OsStr],
    ) -> Result<(std::process::ExitStatus, String, String), String> {
        let output = std::process::Command::new(self.binary()?)
            .args(args)
            .output()
            .map_err(|error| error.to_string())?;
        Ok((
            output.status,
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }

    /// Speak newline-framed JSON-RPC to one `agent mcp` server and return every
    /// stdout line it wrote.
    fn mcp_lines(&self, name: &str, arguments: &serde_json::Value) -> Result<Vec<String>, String> {
        let mut child = std::process::Command::new(self.binary()?)
            .arg("agent")
            .arg("mcp")
            .arg("--full-catalog")
            .arg("--session")
            .arg(&self.session)
            .env_remove("MNEME_MCP_CODE_MODE")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| error.to_string())?;
        {
            let stdin = child
                .stdin
                .as_mut()
                .ok_or_else(|| "the MCP server has no stdin".to_owned())?;
            for message in [
                serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
                serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                    "name":name,
                    "arguments":arguments
                }}),
            ] {
                writeln!(stdin, "{message}").map_err(|error| error.to_string())?;
            }
            stdin.flush().map_err(|error| error.to_string())?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "the MCP server exited with {:?}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok(stdout.lines().map(str::to_owned).collect())
    }

    /// The decoded call reply plus every frame, so a caller can check framing
    /// and the reply together.
    fn mcp(&self, document: &serde_json::Value) -> Result<McpReply, String> {
        self.mcp_tool("mneme_command", &serde_json::json!({"document": document}))
    }

    fn mcp_tool(&self, name: &str, arguments: &serde_json::Value) -> Result<McpReply, String> {
        let lines = self.mcp_lines(name, arguments)?;
        let mut frames = Vec::with_capacity(lines.len());
        for line in &lines {
            let frame: serde_json::Value = serde_json::from_str(line)
                .map_err(|error| format!("MCP stdout line is not JSON: {error}"))?;
            frames.push(frame);
        }
        let call = frames
            .iter()
            .find(|frame| frame.get("id").and_then(serde_json::Value::as_i64) == Some(2))
            .ok_or_else(|| "the MCP server wrote no reply for id 2".to_owned())?
            .clone();
        let initialize = frames
            .iter()
            .find(|frame| frame.get("id").and_then(serde_json::Value::as_i64) == Some(1))
            .ok_or_else(|| "the MCP server wrote no reply for id 1".to_owned())?
            .clone();
        Ok(McpReply {
            initialize,
            call,
            frames,
        })
    }
}

struct McpReply {
    initialize: serde_json::Value,
    call: serde_json::Value,
    frames: Vec<serde_json::Value>,
}

impl McpReply {
    fn tool_value(&self) -> Result<mneme_core::Value, String> {
        let text = self.text()?;
        mneme_core::decode_document(&text).map_err(|error| error.to_string())
    }

    fn text(&self) -> Result<String, String> {
        self.call["result"]["content"][0]["text"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "the MCP tool reply carries no text".to_owned())
    }

    fn is_error(&self) -> Result<bool, String> {
        self.call["result"]["isError"]
            .as_bool()
            .ok_or_else(|| "the MCP tool reply carries no isError flag".to_owned())
    }
}

fn command(operation: &str, payload: mneme_core::Value) -> serde_json::Value {
    command_with_version(operation, payload, 1)
}

/// One agent command encoded as a transport document.
///
/// The command envelope is a tagged value inside the document wrapper, so the
/// decoder sees the same `format`/`version`/`request-id`/`operation`/`payload`
/// members a real client sends. Wrapping the payload in a second document made
/// every command a field-addressed invalid-input instead of exercising the API.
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

/// One tagged command envelope wrapped in a transport document.
///
/// This is the only builder that can carry a member the tagged codec cannot
/// represent, such as an unsupported value tag the compatibility path must
/// refuse.
fn tagged_command_with_version(
    operation: &str,
    version: i64,
    payload: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "format": "mneme.preserves-tagged-json",
        "version": 1,
        "value": {
            "t": "dictionary",
            "entries": [
                {
                    "t": "entry",
                    "key": {"t": "symbol", "v": "format"},
                    "value": {"t": "string", "v": "mneme.agent-command"}
                },
                {
                    "t": "entry",
                    "key": {"t": "symbol", "v": "version"},
                    "value": {"t": "int", "v": version.to_string()}
                },
                {
                    "t": "entry",
                    "key": {"t": "symbol", "v": "request-id"},
                    "value": {"t": "string", "v": format!("eval-{operation}")}
                },
                {
                    "t": "entry",
                    "key": {"t": "symbol", "v": "operation"},
                    "value": {"t": "symbol", "v": operation}
                },
                {
                    "t": "entry",
                    "key": {"t": "symbol", "v": "payload"},
                    "value": payload
                }
            ]
        }
    })
}

fn record_command(base: mneme_core::WorkspaceRevisionId, key: &str) -> serde_json::Value {
    command("record", record_payload(base, key))
}

/// The shared fixture batch with its evidence pinned to the exact source.
///
/// Evidence must name the revision it cites. The shared fixture cites its
/// source with a local reference, which the memory batch validator refuses
/// because it would resolve to whatever revision is current and silently move
/// the quotation; `crates/mneme-cli/tests/agent.rs::record_command` re-pins the
/// same member for the same reason.
fn pinned_fixture_batch() -> Vec<mneme_core::RecordEnvelope> {
    let source = mneme_core::fixtures::source_revision();
    let pinned = mneme_core::Reference::Pinned {
        target: source.record_id,
        revision: source.revision_id,
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value();
    mneme_core::fixtures::fixture_batch()
        .into_iter()
        .map(|mut record| {
            if record.kind == mneme_core::RecordKind::Evidence {
                let _ = record
                    .payload
                    .insert(mneme_core::Symbol::from("source"), pinned.clone());
            }
            record
        })
        .collect()
}

fn record_payload(base: mneme_core::WorkspaceRevisionId, key: &str) -> mneme_core::Value {
    let records = pinned_fixture_batch()
        .iter()
        .map(mneme_core::RecordEnvelope::to_value)
        .collect::<Vec<_>>();
    mneme_core::Value::symbol_dictionary([
        (mneme_core::Symbol::from("scope"), scope_value()),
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

fn scope_value() -> mneme_core::Value {
    mneme_core::Value::record_named(
        "scope",
        vec![
            mneme_core::Value::symbol("project"),
            mneme_core::Value::string("cedar"),
        ],
    )
}

fn accept_command(base: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
    command(
        "accept",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope_value()),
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
            (mneme_core::Symbol::from("decision"), rid(0xa1).to_value()),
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
        (mneme_core::Symbol::from("scope"), scope_value()),
        (mneme_core::Symbol::from("revision"), base.to_value()),
        (
            mneme_core::Symbol::from("query"),
            mneme_core::Value::string("SQLite"),
        ),
        (
            mneme_core::Symbol::from("at"),
            mneme_core::Value::string("1970-01-01T00:00:00.000002Z"),
        ),
        // The enum members are symbols, like every other enum in the command.
        (
            mneme_core::Symbol::from("temporal"),
            mneme_core::Value::symbol("current"),
        ),
        (
            mneme_core::Symbol::from("modes"),
            mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
        ),
    ])
}

fn response_member<'a>(value: &'a mneme_core::Value, name: &str) -> Option<&'a mneme_core::Value> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
}

fn response_status(value: &mneme_core::Value) -> String {
    response_member(value, "status")
        .and_then(mneme_core::Value::as_symbol)
        .map(|symbol| symbol.as_str().to_owned())
        .unwrap_or_else(|| "missing".to_owned())
}

fn response_error_code(value: &mneme_core::Value) -> Option<String> {
    response_member(value, "error")
        .and_then(|error| response_member(error, "code"))
        .and_then(mneme_core::Value::as_symbol)
        .map(|symbol| symbol.as_str().to_owned())
}

/// A response failure with its class and field-addressed diagnostics.
///
/// `status` alone cannot distinguish a compatibility refusal from a malformed
/// member, and the diagnostics are the only part that names the offending path.
fn response_error_text(value: &mneme_core::Value) -> String {
    let status = response_status(value);
    let code = response_error_code(value).unwrap_or_else(|| "none".to_owned());
    let error = response_member(value, "error");
    // A refusal with no field diagnostics explains itself only in its message
    // (for example the memory batch rule that evidence must pin its source), so
    // the message is part of the description, not just the class.
    let message = error
        .and_then(|error| response_member(error, "message"))
        .and_then(mneme_core::Value::as_string)
        .unwrap_or_default();
    let diagnostics = error
        .and_then(|error| response_member(error, "diagnostics"))
        .and_then(mneme_core::Value::as_sequence)
        .map(|items| {
            items
                .iter()
                .filter_map(mneme_core::Value::as_string)
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default();
    format!("status {status:?}, code {code:?}, message {message:?}, diagnostics [{diagnostics}]")
}

fn response_data(value: &mneme_core::Value) -> Option<&mneme_core::Value> {
    response_member(value, "data")
}

fn response_revision(value: &mneme_core::Value) -> Result<mneme_core::WorkspaceRevisionId, String> {
    let data = response_data(value).ok_or_else(|| "the response has no data".to_owned())?;
    let revision = response_member(data, "revision")
        .ok_or_else(|| "the response data has no revision".to_owned())?;
    mneme_core::WorkspaceRevisionId::from_value(revision, &mneme_core::Path::root())
        .map_err(|error| error.to_string())
}

fn decode_direct(document: &serde_json::Value) -> Result<mneme_api::ApiCommand, String> {
    let text = serde_json::to_string(document).map_err(|error| error.to_string())?;
    mneme_api::decode(&text).map_err(|error| api_error_text(&error))
}

/// A compatibility failure with its field-addressed diagnostics.
///
/// The error's own display names only the class; without the diagnostics a
/// failing case cannot say which member the decoder refused.
fn api_error_text(error: &mneme_api::ApiError) -> String {
    let mut text = format!("{}: {}", error.code.as_str(), error.message);
    if !error.diagnostics.is_empty() {
        text.push_str(" [");
        text.push_str(
            &error
                .diagnostics
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        );
        text.push(']');
    }
    text
}

fn fixture_file(
    root: &std::path::Path,
    case: &crate::cases::Case,
    name: &str,
) -> Result<std::path::PathBuf, String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let file = crate::suites::datalog::expected_text(expectation, name, case)?;
    let path = crate::suites::checked_path(root, &file)?;
    if !path.is_file() {
        // A case that cannot find its own input must fail: a missing fixture is
        // never a passing rejection.
        return Err(format!(
            "fixture case {} names {file:?}, which does not exist",
            case.id
        ));
    }
    Ok(path)
}

fn transport_roundtrip(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let path = fixture_file(root, case, "value-file")?;
    let harness = Harness::new()?;
    let (status, stdout, stderr) = harness.cli_args(&[
        std::ffi::OsStr::new("transport"),
        std::ffi::OsStr::new("check"),
        path.as_os_str(),
    ])?;
    let expected = crate::suites::datalog::expected_text(expectation, "stdout-contains", case)?;
    if !status.success() || !stdout.contains(&expected) {
        return Err(format!(
            "the transport check failed: status {status:?}, stdout {stdout:?}, stderr {stderr:?}"
        ));
    }
    Ok(())
}

fn transport_malformed(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let path = fixture_file(root, case, "value-file")?;
    let harness = Harness::new()?;
    let (status, stdout, stderr) = harness.cli_args(&[
        std::ffi::OsStr::new("transport"),
        std::ffi::OsStr::new("check"),
        path.as_os_str(),
    ])?;
    let exit = crate::suites::datalog::expected_count(expectation, "exit-code", case)?;
    if status.code() != i32::try_from(exit).ok() {
        return Err(format!(
            "the malformed transport check exited with {status:?}, expected {exit}"
        ));
    }
    let diagnostic = crate::suites::datalog::expected_text(expectation, "stderr-contains", case)?;
    if !stderr.contains(&diagnostic) {
        return Err(format!(
            "the malformed transport diagnostic {diagnostic:?} is missing from stderr {stderr:?}"
        ));
    }
    if crate::suites::datalog::expected_flag(expectation, "stdout-empty", case)?
        && !stdout.is_empty()
    {
        return Err(format!(
            "the malformed transport check wrote stdout: {stdout:?}"
        ));
    }
    Ok(())
}

fn direct_cli_parity(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let harness = Harness::new()?;
    let revision = harness.setup()?;
    let document = recall_command(revision);
    let direct = harness.service()?.execute(&decode_direct(&document)?);
    if !direct.ok {
        return Err(format!(
            "the direct {} response failed: {}",
            crate::suites::datalog::expected_text(expectation, "operation", case)?,
            response_error_text(&direct.value)
        ));
    }
    let (success, cli) = harness.cli(&document)?;
    if !success {
        return Err("the CLI adapter exited non-zero for a valid command".to_owned());
    }
    if direct.value != cli {
        return Err("the CLI and direct responses differ".to_owned());
    }
    Ok(())
}

fn invalid_command(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let harness = Harness::new()?;
    let base = harness.revision()?;
    let version = i64::try_from(crate::suites::datalog::expected_count(
        expectation,
        "version",
        case,
    )?)
    .map_err(|_| "the fixture version does not fit i64".to_owned())?;
    let document = command_with_version("recall", recall_payload(base), version);
    let (status, stdout, _stderr) = harness.agent_execute(&document)?;
    let exit = crate::suites::datalog::expected_count(expectation, "exit-code", case)?;
    if status.code() != i32::try_from(exit).ok() {
        return Err(format!(
            "an unsupported {version} command exited with {status:?}"
        ));
    }
    let value = mneme_core::decode_document(&stdout).map_err(|error| error.to_string())?;
    let expected = crate::suites::datalog::expected_text(expectation, "status", case)?;
    if response_status(&value) != expected
        || response_error_code(&value).as_deref() != Some(expected.as_str())
    {
        return Err(format!(
            "an unsupported version produced {}",
            response_error_text(&value)
        ));
    }
    if harness.revision()? != base {
        return Err("an unsupported version mutated the workspace".to_owned());
    }
    Ok(())
}

fn check_frames(reply: &McpReply, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let expected = crate::suites::datalog::expected_count(expectation, "stdout-frames", case)?;
    if reply.frames.len() != expected {
        return Err(format!(
            "the MCP server wrote {} stdout frames, expected {expected}",
            reply.frames.len()
        ));
    }
    for frame in &reply.frames {
        if frame.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
            return Err(format!("an MCP stdout frame is not JSON-RPC: {frame}"));
        }
        if frame.get("id").is_none() {
            return Err(format!("an MCP stdout frame carries no id: {frame}"));
        }
    }
    if reply.initialize["result"]["protocolVersion"]
        .as_str()
        .is_none()
    {
        return Err("the MCP initialize reply names no protocol version".to_owned());
    }
    Ok(())
}

fn mcp_parity(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let harness = Harness::new()?;
    let revision = harness.setup()?;
    let document = recall_command(revision);
    let direct = harness.service()?.execute(&decode_direct(&document)?);
    let reply = harness.mcp(&document)?;
    check_frames(&reply, case)?;
    if reply.is_error()? != !direct.ok {
        return Err(format!(
            "the MCP isError flag is {}, but the direct call {}",
            reply.is_error()?,
            if direct.ok { "succeeded" } else { "failed" }
        ));
    }
    if !direct.ok {
        return Err(format!(
            "the parity case needs a successful direct call: {}",
            response_error_text(&direct.value)
        ));
    }
    let mcp = reply.tool_value()?;
    if direct.value != mcp {
        return Err("the MCP and direct result documents differ".to_owned());
    }
    Ok(())
}

fn mcp_unsupported(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let harness = Harness::new()?;
    let base = harness.revision()?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    // A record carrying an unregistered schema version is a compatibility
    // failure, not a malformed request, and it must not be committed.
    let record_file = fixture_file(root, case, "record-file")?;
    let record_text = std::fs::read_to_string(&record_file).map_err(|error| error.to_string())?;
    let record = mneme_core::decode_document(&record_text).map_err(|error| error.to_string())?;
    let schema_document = command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("mcp-schema-version"),
            ),
            (
                mneme_core::Symbol::from("records"),
                mneme_core::Value::sequence(vec![record]),
            ),
        ]),
    );
    let reply = harness.mcp(&schema_document)?;
    check_frames(&reply, case)?;
    let schema_value = reply.tool_value()?;
    if !reply.is_error()? || response_status(&schema_value) != status {
        return Err(format!(
            "an unregistered record schema version was not a structured error: isError {}, {}",
            reply.is_error()?,
            response_error_text(&schema_value)
        ));
    }
    // The same envelope with an unsupported value tag, on a mutating operation.
    let tag = crate::suites::datalog::expected_text(expectation, "tag", case)?;
    let tagged = tagged_command_with_version("record", 1, serde_json::json!({"t": tag}));
    let reply = harness.mcp(&tagged)?;
    check_frames(&reply, case)?;
    let tag_value = reply.tool_value()?;
    if !reply.is_error()? || response_status(&tag_value) != status {
        return Err(format!(
            "an unsupported value tag was not a structured error: isError {}, {}",
            reply.is_error()?,
            response_error_text(&tag_value)
        ));
    }
    if harness.revision()? != base {
        return Err("a rejected MCP command mutated the workspace".to_owned());
    }
    Ok(())
}

fn at() -> mneme_core::Timestamp {
    mneme_core::Timestamp::from_nanos(2_000)
}

fn read_commands(scope: mneme_core::ScopeId) -> Vec<(&'static str, mneme_api::ApiCommand)> {
    vec![
        (
            "recall",
            mneme_api::ApiCommand::Recall {
                request_id: "cross-scope-recall".to_owned(),
                scope: scope.clone(),
                revision: None,
                query: "SQLite".to_owned(),
                at: at(),
                temporal: mneme_recall::TemporalMode::Current,
                modes: std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
                structured: None,
                allow_stale: false,
                allow_fallback: true,
                allow_partial: true,
                include_disputed: false,
                include_hypothetical: false,
                max_items: 8,
                max_context_bytes: 4096,
                max_quote_bytes: 1024,
                max_time_ms: 500,
                options: None,
            },
        ),
        (
            "explain",
            mneme_api::ApiCommand::Explain {
                request_id: "cross-scope-explain".to_owned(),
                scope: scope.clone(),
                assertion: rid(0x40),
                max_nodes: 64,
                max_excerpt_bytes: 4096,
            },
        ),
        (
            "resume",
            mneme_api::ApiCommand::Resume {
                request_id: "cross-scope-resume".to_owned(),
                scope: scope.clone(),
                checkpoint: rid(0x60),
            },
        ),
        (
            "proposal.inspect",
            mneme_api::ApiCommand::ProposalInspect {
                request_id: "cross-scope-inspect".to_owned(),
                scope,
                assertion: rid(0x40),
            },
        ),
    ]
}

fn cross_scope(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    let operations = declared_operations(expectation, case)?;
    let harness = Harness::new()?;
    let service = harness.service()?;
    let base = harness.revision()?;
    let other = other_scope()?;
    let write = cross_scope_write(other.clone(), base);
    check_denied(&service, &write, &status, "record")?;
    let exercised = exercise_denials(&service, other, &status)?;
    check_denial_set(&harness, &exercised, &operations, base)?;
    // Positive control: the same operation shape succeeds inside the session's
    // authorized scope, so the denial is about the scope, not a broken command.
    if crate::suites::datalog::expected_flag(expectation, "authorized-control", case)? {
        check_authorized_recall(&service)?;
    }
    Ok(())
}

fn declared_operations(
    expectation: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<Vec<String>, String> {
    crate::suites::datalog::member(expectation, "operations", case)?
        .as_array()
        .ok_or_else(|| format!("fixture case {} value.operations must be an array", case.id))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "value.operations must hold strings".to_owned())
        })
        .collect()
}

fn cross_scope_write(
    scope: mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
) -> mneme_api::ApiCommand {
    mneme_api::ApiCommand::Record {
        request_id: "cross-scope-record".to_owned(),
        scope,
        base,
        key: "cross-scope".to_owned(),
        records: pinned_fixture_batch(),
        sources: vec![mneme_store::SourceBlobDraft::inline(
            mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
            "text/asciidoc".into(),
        )],
    }
}

fn exercise_denials(
    service: &mneme_api::ApiService,
    other: mneme_core::ScopeId,
    status: &str,
) -> Result<Vec<&'static str>, String> {
    let reads = read_commands(other);
    let mut exercised = Vec::with_capacity(reads.len().saturating_add(1));
    exercised.push("record");
    for (name, command) in reads {
        check_denied(service, &command, status, name)?;
        exercised.push(name);
    }
    Ok(exercised)
}

fn check_denial_set(
    harness: &Harness,
    exercised: &[&str],
    operations: &[String],
    base: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    if exercised != operations {
        return Err(format!(
            "the case exercised {exercised:?}, but the fixture declares {operations:?}"
        ));
    }
    if harness.revision()? != base {
        return Err("a denied command mutated the workspace".to_owned());
    }
    Ok(())
}

fn check_authorized_recall(service: &mneme_api::ApiService) -> Result<(), String> {
    let authorized = service.execute(&authorized_recall_command()?);
    if !authorized.ok || response_status(&authorized.value) != "ok" {
        return Err("an authorized recall was not served".to_owned());
    }
    Ok(())
}

fn authorized_recall_command() -> Result<mneme_api::ApiCommand, String> {
    Ok(mneme_api::ApiCommand::Recall {
        request_id: "authorized-recall".to_owned(),
        scope: scope()?,
        revision: None,
        query: "SQLite".to_owned(),
        at: at(),
        temporal: mneme_recall::TemporalMode::Current,
        modes: std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
        structured: None,
        allow_stale: false,
        allow_fallback: true,
        allow_partial: true,
        include_disputed: false,
        include_hypothetical: false,
        max_items: 8,
        max_context_bytes: 4096,
        max_quote_bytes: 1024,
        max_time_ms: 500,
        options: None,
    })
}

fn check_denied(
    service: &mneme_api::ApiService,
    command: &mneme_api::ApiCommand,
    status: &str,
    name: &str,
) -> Result<(), String> {
    let response = service.execute(command);
    if response.ok {
        return Err(format!("the cross-scope {name} command was served"));
    }
    if response_status(&response.value) != status
        || response_error_code(&response.value).as_deref() != Some(status)
    {
        return Err(format!(
            "the cross-scope {name} command reported {}",
            response_error_text(&response.value)
        ));
    }
    if response_data(&response.value) != Some(&mneme_core::Value::symbol("none")) {
        return Err(format!(
            "the denied {name} command disclosed a data payload"
        ));
    }
    Ok(())
}

fn idempotency(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let harness = Harness::new()?;
    let service = harness.service()?;
    let base = harness.revision()?;
    let command_scope = scope()?;
    let sources = fixture_sources();
    let command = |records: Vec<mneme_core::RecordEnvelope>| {
        retry_command(command_scope.clone(), base, sources.clone(), records)
    };
    let first = service.execute(&command(pinned_fixture_batch()));
    let retry = service.execute(&command(pinned_fixture_batch()));
    check_retry(&first, &retry, expectation, case)?;
    // Reusing the key with different content is a conflict only when that
    // content is itself a valid command: dropping a record whose reference the
    // batch still makes would be an invalid command, a different refusal that
    // says nothing about idempotency.
    let conflict = service.execute(&command(vec![changed_retry_entity()]));
    check_changed_retry(&conflict, expectation, case)?;
    Ok(())
}

fn fixture_sources() -> Vec<mneme_store::SourceBlobDraft> {
    vec![mneme_store::SourceBlobDraft::inline(
        mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
        "text/asciidoc".into(),
    )]
}

fn retry_command(
    scope: mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    sources: Vec<mneme_store::SourceBlobDraft>,
    records: Vec<mneme_core::RecordEnvelope>,
) -> mneme_api::ApiCommand {
    mneme_api::ApiCommand::Record {
        request_id: "retry-key".to_owned(),
        scope,
        base,
        key: "retry-key".to_owned(),
        records,
        sources,
    }
}

fn changed_retry_entity() -> mneme_core::RecordEnvelope {
    let mut changed_entity = mneme_core::fixtures::entity();
    changed_entity.record_id = rid(0xfe);
    changed_entity.revision_id = mneme_core::RevisionId::from_bytes([0xef; 16]);
    changed_entity
}

fn check_retry(
    first: &mneme_api::CallResponse,
    retry: &mneme_api::CallResponse,
    expectation: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<(), String> {
    if !first.ok || !retry.ok {
        return Err(format!(
            "the fixture record command failed: first {}, retry {}",
            response_error_text(&first.value),
            response_error_text(&retry.value)
        ));
    }
    if crate::suites::datalog::expected_flag(expectation, "retry-equal", case)?
        && first.value != retry.value
    {
        return Err("an idempotent retry changed its result".to_owned());
    }
    Ok(())
}

fn check_changed_retry(
    conflict: &mneme_api::CallResponse,
    expectation: &serde_json::Value,
    case: &crate::cases::Case,
) -> Result<(), String> {
    if conflict.ok
        || response_status(&conflict.value)
            != crate::suites::datalog::expected_text(expectation, "changed-status", case)?
    {
        return Err(format!(
            "a changed retry reported {}",
            response_error_text(&conflict.value)
        ));
    }
    Ok(())
}

fn unsupported_no_mutation(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<(), String> {
    let expectation = crate::suites::datalog::expectation(case)?;
    let status = crate::suites::datalog::expected_text(expectation, "status", case)?;
    let harness = Harness::new()?;
    let base = harness.revision()?;
    let version = i64::try_from(crate::suites::datalog::expected_count(
        expectation,
        "version",
        case,
    )?)
    .map_err(|_| "the fixture version does not fit i64".to_owned())?;
    let document = command_with_version("record", record_payload(base, "unsupported"), version);
    let text = serde_json::to_string(&document).map_err(|error| error.to_string())?;
    match mneme_api::decode(&text) {
        Ok(_) => return Err("an unsupported command version was accepted".to_owned()),
        Err(error) => {
            if error.code.as_str() != status {
                return Err(format!(
                    "an unsupported version reported {}",
                    api_error_text(&error)
                ));
            }
        }
    }
    // A record carrying an unregistered schema version must be refused by the
    // decoder, before any commit is attempted.
    let record_file = fixture_file(root, case, "record-file")?;
    let record_text = std::fs::read_to_string(&record_file).map_err(|error| error.to_string())?;
    let record = mneme_core::decode_document(&record_text).map_err(|error| error.to_string())?;
    let record_document = command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("scope"), scope_value()),
            (mneme_core::Symbol::from("base-revision"), base.to_value()),
            (
                mneme_core::Symbol::from("idempotency-key"),
                mneme_core::Value::string("schema-version"),
            ),
            (
                mneme_core::Symbol::from("records"),
                mneme_core::Value::sequence(vec![record]),
            ),
        ]),
    );
    let record_text = serde_json::to_string(&record_document).map_err(|error| error.to_string())?;
    match mneme_api::decode(&record_text) {
        Ok(_) => return Err("an unregistered record schema version was accepted".to_owned()),
        Err(error) => {
            if error.code.as_str() != status {
                return Err(format!(
                    "an unregistered record schema version reported {}",
                    api_error_text(&error)
                ));
            }
        }
    }
    if harness.revision()? != base {
        return Err("a version check mutated the workspace".to_owned());
    }
    Ok(())
}

/// One declared case for the root-aware API checks.
struct ApiScenario {
    id: &'static str,
    expect: &'static str,
    run: fn(&std::path::Path, &crate::cases::Case) -> Result<(), String>,
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
    suite: &str,
    capability: &str,
    scenarios: &[ApiScenario],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            let Some(scenario) = scenarios.iter().find(|scenario| scenario.id == case.id) else {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("no scenario is declared for case id {:?}", case.id),
                ));
                continue;
            };
            if case.expect != scenario.expect {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!(
                        "fixture declares expectation {:?} but this case implements {:?}",
                        case.expect, scenario.expect
                    ),
                ));
                continue;
            }
            if !seen.insert(scenario.id) {
                outcomes.push(crate::summary::CaseOutcome::failed(
                    &case.id,
                    format!("suite {suite} declares scenario {:?} twice", scenario.id),
                ));
                continue;
            }
            outcomes.push(crate::summary::CaseOutcome::resolved(
                &case.id,
                case.declared_skip(),
                (scenario.run)(root, &case),
            ));
        }
    }
    outcomes.reserve(scenarios.len());
    for scenario in scenarios {
        if !seen.contains(scenario.id) {
            outcomes.push(crate::summary::CaseOutcome::failed(
                scenario.id,
                "no fixture case implements this declared scenario".to_owned(),
            ));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        suite, capability, outcomes,
    ))
}

/// The api/cli scenarios this runner implements.
const CLI_SCENARIOS: &[ApiScenario] = &[
    ApiScenario {
        id: "transport-check-roundtrip",
        expect: "transport-roundtrip",
        run: transport_roundtrip,
    },
    ApiScenario {
        id: "transport-check-malformed-is-rejected",
        expect: "transport-reject",
        run: transport_malformed,
    },
    ApiScenario {
        id: "direct-and-cli-recall-match",
        expect: "cli-parity",
        run: direct_cli_parity,
    },
    ApiScenario {
        id: "invalid-command-is-structured",
        expect: "unsupported-version",
        run: invalid_command,
    },
];

/// The api/mcp scenarios this runner implements.
const MCP_SCENARIOS: &[ApiScenario] = &[
    ApiScenario {
        id: "mcp-command-matches-direct",
        expect: "mcp-parity",
        run: mcp_parity,
    },
    ApiScenario {
        id: "mcp-unsupported-tag-is-structured",
        expect: "mcp-refusal",
        run: mcp_unsupported,
    },
];

/// The api/errors scenarios this runner implements.
const ERROR_SCENARIOS: &[ApiScenario] = &[
    ApiScenario {
        id: "cross-scope-denied-before-content",
        expect: "cross-scope",
        run: cross_scope,
    },
    ApiScenario {
        id: "idempotent-retry-and-changed-key-conflict",
        expect: "idempotency",
        run: idempotency,
    },
    ApiScenario {
        id: "unsupported-version-no-mutation",
        expect: "version-refusal",
        run: unsupported_no_mutation,
    },
];

fn typed_recall(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let harness = Harness::new()?;
    let revision = harness.setup()?;
    let mut arguments = case
        .value
        .clone()
        .ok_or_else(|| "typed arguments are missing".to_owned())?;
    arguments["revision"] = serde_json::json!(revision.to_hex());
    let direct = harness
        .service()?
        .execute(&decode_direct(&recall_command(revision))?);
    let reply = harness.mcp_tool("mneme_recall", &arguments)?;
    if !direct.ok || reply.is_error()? || reply.tool_value()? != direct.value {
        return Err("typed MCP recall differs from the successful shared API result".to_owned());
    }
    Ok(())
}

fn typed_refusal(_root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let harness = Harness::new()?;
    let revision = harness.setup()?;
    let arguments = case
        .value
        .as_ref()
        .ok_or_else(|| "typed refusal arguments are missing".to_owned())?;
    let reply = harness.mcp_tool("mneme_record", arguments)?;
    let value = reply.tool_value()?;
    if !reply.is_error()? || !response_error_text(&value).contains("unsupported-version") {
        return Err(format!(
            "future-version record request was not refused before field decoding: {value:?}"
        ));
    }
    if harness.revision()? != revision {
        return Err("refused typed MCP call mutated committed state".to_owned());
    }
    Ok(())
}

const TYPED_SCENARIOS: &[ApiScenario] = &[
    ApiScenario {
        id: "typed-recall-shares-api-result",
        expect: "typed-parity",
        run: typed_recall,
    },
    ApiScenario {
        id: "typed-future-contract-refused-before-fields",
        expect: "typed-refusal",
        run: typed_refusal,
    },
];

/// Operation-specific wrappers execute the same authorized service over real stdio.
pub fn typed_tools(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "api/typed-tools",
        "typed-mcp-tools",
        TYPED_SCENARIOS,
    )
}

pub fn cli(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "api/cli", "agent-memory-api", CLI_SCENARIOS)
}

pub fn mcp(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures, "api/mcp", "agent-memory-api", MCP_SCENARIOS)
}

pub fn errors(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(
        root,
        fixtures,
        "api/errors",
        "agent-memory-api",
        ERROR_SCENARIOS,
    )
}
