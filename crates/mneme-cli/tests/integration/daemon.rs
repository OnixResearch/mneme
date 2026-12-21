//! Persistent multi-client daemon (`mnemed`, issue #174) end to end.
//!
//! Every test drives the real `mnemed` and `mneme` binaries against a fresh
//! workspace: concurrent Unix-socket clients, the authenticated loopback
//! Streamable HTTP MCP endpoint, erasure-barrier invalidation with its live
//! event, and the thin stdio proxy with its embedded fallback.

use std::io::{BufRead as _, Read as _, Write as _};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const AT: &str = "1970-01-01T00:00:00.000002Z";
const CEDAR: &str = "project:cedar";
const CLIENTS: u8 = 16;
const WRITES_PER_CLIENT: u8 = 4;
const IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

fn fail(message: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    message.into().into()
}

fn scope() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn symbol(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

/// One tagged `mneme.agent-command` document.
fn command(operation: &str, payload: mneme_core::Value) -> serde_json::Value {
    mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            symbol("format"),
            mneme_core::Value::string("mneme.agent-command"),
        ),
        (symbol("version"), mneme_core::Value::integer(1)),
        (
            symbol("request-id"),
            mneme_core::Value::string(format!("daemon-{operation}")),
        ),
        (symbol("operation"), mneme_core::Value::symbol(operation)),
        (symbol("payload"), payload),
    ]))
}

/// Record the shared fixture batch, with evidence pinned to its source revision.
fn record_fixture(base: mneme_core::WorkspaceRevisionId) -> TestResult<serde_json::Value> {
    let source = mneme_core::fixtures::source_revision();
    let pinned = mneme_core::Reference::Pinned {
        target: source.record_id,
        revision: source.revision_id,
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value();
    let records = mneme_core::fixtures::fixture_batch()
        .into_iter()
        .map(|mut record| {
            if record.kind == mneme_core::RecordKind::Evidence {
                record.payload.insert(symbol("source"), pinned.clone());
            }
            record.to_value()
        })
        .collect();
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
    let document = command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), scope()?.to_value()),
            (symbol("base-revision"), base.to_value()),
            (symbol("idempotency-key"), mneme_core::Value::string("seed")),
            (symbol("records"), mneme_core::Value::sequence(records)),
            (
                symbol("sources"),
                mneme_core::Value::sequence(vec![source_blob]),
            ),
        ]),
    );
    assert!(document.is_object(), "the record command is a JSON object");
    assert!(
        document.get("value").is_some(),
        "the record command carries its value"
    );
    Ok(document)
}

/// Forget the fixture's source revision: an erasure barrier.
fn forget_source(base: mneme_core::WorkspaceRevisionId) -> TestResult<serde_json::Value> {
    Ok(command(
        "forget",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), scope()?.to_value()),
            (symbol("base-revision"), base.to_value()),
            (
                symbol("idempotency-key"),
                mneme_core::Value::string("erase"),
            ),
            (
                symbol("selector"),
                mneme_core::Value::symbol_dictionary([
                    (symbol("kind"), mneme_core::Value::symbol("source")),
                    (
                        symbol("target"),
                        mneme_core::fixtures::source_revision_id().to_value(),
                    ),
                ]),
            ),
        ]),
    ))
}

/// One distinct checkpoint record per client and iteration.
fn checkpoint(
    base: mneme_core::WorkspaceRevisionId,
    writer: WriterId,
) -> TestResult<serde_json::Value> {
    let mut record = [0xc1_u8; 16];
    record[1] = writer.client;
    record[2] = writer.iteration;
    assert_eq!(
        record[1], writer.client,
        "the checkpoint record names its writer"
    );
    let mut revision = [0xc2_u8; 16];
    revision[1] = writer.client;
    revision[2] = writer.iteration;
    assert_eq!(
        revision[2], writer.iteration,
        "the checkpoint revision names its iteration"
    );
    let envelope = mneme_memory::build_checkpoint(
        mneme_core::RecordId::from_bytes(record),
        mneme_core::RevisionId::from_bytes(revision),
        &scope()?,
        mneme_memory::CheckpointOptions {
            goal: "exercise the daemon writer queue",
            state: "waiting",
            episodes: &[],
            verified_outcomes: &[],
            revision: base,
            note: None,
        },
    )
    .into_envelope(mneme_core::RecordedTime::new(
        mneme_core::Timestamp::from_nanos(5_000),
        5,
    ));
    let key = format!("checkpoint-{}-{}", writer.client, writer.iteration);
    Ok(command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), scope()?.to_value()),
            (symbol("base-revision"), base.to_value()),
            (symbol("idempotency-key"), mneme_core::Value::string(key)),
            (
                symbol("records"),
                mneme_core::Value::sequence(vec![envelope.to_value()]),
            ),
            (symbol("sources"), mneme_core::Value::sequence(Vec::new())),
        ]),
    ))
}

/// Which client and iteration one write belongs to.
#[derive(Clone, Copy)]
struct WriterId {
    client: u8,
    iteration: u8,
}

/// One typed recall request.
struct Recall<'a> {
    id: &'a str,
    scope: &'a str,
    revision: Option<mneme_core::WorkspaceRevisionId>,
}

/// Typed `mneme_recall` arguments.
fn recall_arguments(request: &Recall<'_>) -> serde_json::Value {
    let mut arguments = serde_json::json!({
        "contract_version": 1,
        "request_id": request.id,
        "scope": request.scope,
        "query": "SQLite",
        "at": AT,
        "temporal": "current",
        "modes": ["lexical"],
    });
    if let (Some(object), Some(revision)) = (arguments.as_object_mut(), request.revision) {
        object.insert("revision".to_owned(), revision.to_hex().into());
    }
    arguments
}

fn tool_call(id: u64, name: &str, arguments: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments },
    })
}

/// The text a `tools/call` answer carries and whether it reports an error.
fn tool_output(frame: &serde_json::Value) -> TestResult<(bool, String)> {
    let result = &frame["result"];
    let text = result["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail(format!("no tool text in {frame}")))?;
    let is_error = result["isError"]
        .as_bool()
        .ok_or_else(|| fail(format!("no isError in {frame}")))?;
    Ok((is_error, text.to_owned()))
}

/// One member of a tagged result dictionary.
fn field<'a>(value: &'a mneme_core::Value, name: &str) -> Option<&'a mneme_core::Value> {
    value.as_dictionary()?.get(&mneme_core::Value::symbol(name))
}

fn error_code(text: &str) -> TestResult<Option<String>> {
    let value = mneme_core::decode_document(text).map_err(|error| fail(format!("{error:?}")))?;
    Ok(field(&value, "error")
        .and_then(|error| field(error, "code"))
        .and_then(mneme_core::Value::as_symbol)
        .map(|code| code.as_str().to_owned()))
}

fn request_id(text: &str) -> TestResult<Option<String>> {
    let value = mneme_core::decode_document(text).map_err(|error| fail(format!("{error:?}")))?;
    Ok(field(&value, "request-id")
        .and_then(mneme_core::Value::as_string)
        .map(str::to_owned))
}

/// A fresh workspace with a session granting `project:cedar` and `project:oak`.
struct Vault {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: std::path::PathBuf,
    socket: std::path::PathBuf,
}

impl Vault {
    fn new() -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        mneme_store::Workspace::create(
            &root,
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )?;
        let session = temp.path().join("session.json");
        std::fs::write(
            &session,
            serde_json::to_vec(&serde_json::json!({
                "principal": "daemon-agent",
                "workspace_root": root,
                "scopes": [CEDAR, "project:oak"],
            }))?,
        )?;
        let socket = temp.path().join("run").join("mnemed.sock");
        assert!(
            socket.ends_with("mnemed.sock"),
            "the socket is named mnemed.sock"
        );
        assert!(
            session.ends_with("session.json"),
            "the session sits beside the workspace"
        );
        Ok(Self {
            _temp: temp,
            root,
            session,
            socket,
        })
    }

    fn revision(&self) -> TestResult<mneme_core::WorkspaceRevisionId> {
        let workspace = mneme_store::Workspace::open(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        Ok(workspace.current_revision()?)
    }

    /// Execute one command out of band, directly on the engine.
    fn direct(&self, document: &serde_json::Value) -> TestResult<mneme_api::CallResponse> {
        let command = mneme_api::decode(&document.to_string())?;
        let session = mneme_api::LocalSession::load(&self.session)?;
        Ok(mneme_api::ApiService::new(session).execute(&command))
    }

    /// Record the fixture batch; the revision it produced.
    fn seed(&self) -> TestResult<mneme_core::WorkspaceRevisionId> {
        let response = self.direct(&record_fixture(self.revision()?)?)?;
        assert!(response.ok, "seed failed: {:?}", response.value);
        self.revision()
    }

    fn socket_arg(&self) -> TestResult<&str> {
        self.socket
            .to_str()
            .ok_or_else(|| fail("socket path is not UTF-8"))
    }

    fn session_arg(&self) -> TestResult<&str> {
        self.session
            .to_str()
            .ok_or_else(|| fail("session path is not UTF-8"))
    }
}

/// The daemon's loopback HTTP endpoint and its bearer token.
struct Endpoint {
    address: String,
    token: String,
}

/// A running `mnemed serve`, killed when dropped.
struct Daemon {
    child: std::process::Child,
    announce: serde_json::Value,
}

impl Daemon {
    fn start(vault: &Vault, extra: &[&str]) -> TestResult<Self> {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mnemed"))
            .args(["serve", "--session", vault.session_arg()?])
            .args(["--socket", vault.socket_arg()?])
            .args(extra)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| fail("no daemon stdout"))?;
        let mut line = String::new();
        std::io::BufReader::new(stdout).read_line(&mut line)?;
        let announce: serde_json::Value = serde_json::from_str(&line)
            .map_err(|error| fail(format!("daemon did not start ({error}): {line:?}")))?;
        assert!(
            announce.is_object(),
            "the daemon announced a JSON object: {announce}"
        );
        assert_eq!(announce["ready"], true, "{announce}");
        Ok(Self { child, announce })
    }

    fn endpoint(&self) -> TestResult<Endpoint> {
        let address = self.announce["http"]
            .as_str()
            .ok_or_else(|| fail("no HTTP endpoint announced"))?;
        let token = std::fs::read_to_string(self.token_file()?)?;
        Ok(Endpoint {
            address: address.to_owned(),
            token: token.trim().to_owned(),
        })
    }

    fn token_file(&self) -> TestResult<std::path::PathBuf> {
        self.announce["tokenFile"]
            .as_str()
            .map(std::path::PathBuf::from)
            .ok_or_else(|| fail("no token file announced"))
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if self.child.kill().is_ok()
            && let Err(error) = self.child.wait()
        {
            eprintln!("mnemed did not exit: {error}");
        }
    }
}

/// Send one frame over the daemon socket and read its one reply.
fn exchange(socket: &std::path::Path, frame: &serde_json::Value) -> TestResult<serde_json::Value> {
    let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    writeln!(stream, "{frame}")?;
    let mut line = String::new();
    std::io::BufReader::new(stream).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// One MCP message answered inside `scope` over the Unix socket.
fn socket_mcp(
    socket: &std::path::Path,
    scope: &str,
    message: &serde_json::Value,
) -> TestResult<serde_json::Value> {
    let reply = exchange(
        socket,
        &serde_json::json!({ "v": 1, "op": "mcp", "scope": scope, "body": message }),
    )?;
    if reply["ok"] != true {
        return Err(fail(format!("daemon refused: {reply}")));
    }
    Ok(reply["body"].clone())
}

fn daemon_status(socket: &std::path::Path) -> TestResult<serde_json::Value> {
    let reply = exchange(socket, &serde_json::json!({ "v": 1, "op": "status" }))?;
    assert_eq!(reply["ok"], true, "{reply}");
    Ok(reply["status"].clone())
}

fn counter(status: &serde_json::Value, name: &str) -> TestResult<u64> {
    status[name]
        .as_u64()
        .ok_or_else(|| fail(format!("no {name} in {status}")))
}

fn status_revision(status: &serde_json::Value) -> TestResult<mneme_core::WorkspaceRevisionId> {
    let text = status["state"]["revision"]
        .as_str()
        .ok_or_else(|| fail(format!("no revision in {status}")))?;
    Ok(mneme_core::WorkspaceRevisionId::from_hex(text)?)
}

/// Assert one recall answer succeeded, carries the fixture, and is addressed
/// to `expected` request identity.
fn assert_recalled(frame: &serde_json::Value, expected: &str) -> TestResult {
    let (is_error, text) = tool_output(frame)?;
    assert!(!is_error, "recall failed: {text}");
    assert!(text.contains("SQLite"), "recall lost the fixture: {text}");
    assert!(!text.contains("locked"), "SQLite lock error: {text}");
    assert_eq!(request_id(&text)?.as_deref(), Some(expected));
    Ok(())
}

/// Commit one checkpoint, retrying only when another client moved the base.
fn write_through_daemon(socket: &std::path::Path, writer: WriterId) -> TestResult {
    for attempt in 0..512_u32 {
        let base = status_revision(&daemon_status(socket)?)?;
        let document = checkpoint(base, writer)?;
        let id = u64::from(attempt).saturating_add(1_000);
        let frame = socket_mcp(
            socket,
            CEDAR,
            &tool_call(
                id,
                "mneme_command",
                serde_json::json!({ "document": document }),
            ),
        )?;
        let (is_error, text) = tool_output(&frame)?;
        assert!(!text.contains("locked"), "SQLite lock error: {text}");
        assert!(!text.contains("busy"), "SQLite busy error: {text}");
        if !is_error {
            return Ok(());
        }
        if error_code(&text)?.as_deref() != Some("conflict") {
            return Err(fail(format!("write failed: {text}")));
        }
    }
    Err(fail("write never found a current base"))
}

fn client_session(socket: &std::path::Path, client: u8) -> TestResult {
    for iteration in 0..WRITES_PER_CLIENT {
        let request = format!("client-{client}-read-{iteration}");
        let frame = socket_mcp(
            socket,
            CEDAR,
            &tool_call(
                1,
                "mneme_recall",
                recall_arguments(&Recall {
                    id: &request,
                    scope: CEDAR,
                    revision: None,
                }),
            ),
        )?;
        assert!(frame.is_object(), "the MCP answer is a JSON object");
        assert_recalled(&frame, &request)?;
        assert!(
            frame["result"].is_object(),
            "the recall answer carries a result object"
        );
        write_through_daemon(socket, WriterId { client, iteration })?;
    }
    Ok(())
}

fn join_all(handles: Vec<std::thread::JoinHandle<TestResult>>) -> TestResult {
    for handle in handles {
        handle.join().map_err(|_| fail("client thread stopped"))??;
    }
    Ok(())
}

#[test]
fn sixteen_clients_share_warm_reads_and_one_serialized_writer() -> TestResult {
    let vault = Vault::new()?;
    vault.seed()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let before = daemon_status(&vault.socket)?;
    let handles = (0..CLIENTS)
        .map(|client| {
            let socket = vault.socket.clone();
            std::thread::spawn(move || client_session(&socket, client))
        })
        .collect();
    join_all(handles)?;
    let written = daemon_status(&vault.socket)?;
    let committed =
        counter(&written["state"], "sequence")? - counter(&before["state"], "sequence")?;
    assert_eq!(committed, u64::from(CLIENTS) * u64::from(WRITES_PER_CLIENT));

    // One read warms the unchanged revision; sixteen concurrent clients then
    // all read it warm, each answered under its own request identity.
    let warm = tool_call(
        2,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "warm",
            scope: CEDAR,
            revision: None,
        }),
    );
    assert_recalled(&socket_mcp(&vault.socket, CEDAR, &warm)?, "warm")?;
    let warmed = daemon_status(&vault.socket)?;
    let handles = (0..CLIENTS)
        .map(|client| {
            let socket = vault.socket.clone();
            std::thread::spawn(move || -> TestResult {
                let request = format!("warm-{client}");
                let call = tool_call(
                    3,
                    "mneme_recall",
                    recall_arguments(&Recall {
                        id: &request,
                        scope: CEDAR,
                        revision: None,
                    }),
                );
                assert_recalled(&socket_mcp(&socket, CEDAR, &call)?, &request)
            })
        })
        .collect();
    join_all(handles)?;
    let after = daemon_status(&vault.socket)?;
    assert_eq!(
        counter(&after, "warmHits")? - counter(&warmed, "warmHits")?,
        u64::from(CLIENTS)
    );
    assert_eq!(
        counter(&after, "coldReads")?,
        counter(&warmed, "coldReads")?
    );
    assert_eq!(after["state"], written["state"]);
    Ok(())
}

/// One HTTP/1.1 request on the daemon's loopback endpoint.
struct HttpCall<'a> {
    method: &'a str,
    path: &'a str,
    token: Option<&'a str>,
    body: &'a str,
}

/// One request naming `host` (the endpoint's address) in its `Host` header.
fn http_request(host: &str, call: &HttpCall<'_>) -> String {
    let authorization = call
        .token
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    format!(
        "{} {} HTTP/1.1\r\nHost: {host}\r\n{authorization}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        call.method,
        call.path,
        call.body.len(),
        call.body
    )
}

fn http(address: &str, call: &HttpCall<'_>) -> TestResult<(u16, String)> {
    raw_http(address.parse()?, &http_request(address, call))
}

/// Send `request` verbatim; the status and body of the answer.
fn raw_http(address: std::net::SocketAddr, request: &str) -> TestResult<(u16, String)> {
    let mut stream = std::net::TcpStream::connect(address)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(request.as_bytes())?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let status = response
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| fail(format!("no status line in {response:?}")))?;
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    Ok((status, body))
}

fn http_mcp(endpoint: &Endpoint, message: &serde_json::Value) -> TestResult<serde_json::Value> {
    let body = message.to_string();
    let call = HttpCall {
        method: "POST",
        path: "/mcp",
        token: Some(&endpoint.token),
        body: &body,
    };
    let (status, body) = http(&endpoint.address, &call)?;
    assert_eq!(status, 200, "{body}");
    Ok(serde_json::from_str(&body)?)
}

fn assert_refused_tool(frame: &serde_json::Value) -> TestResult {
    let (is_error, text) = tool_output(frame)?;
    assert!(is_error, "cross-scope call was served: {text}");
    assert_eq!(error_code(&text)?.as_deref(), Some("denied"), "{text}");
    assert!(!text.contains("SQLite"), "refusal leaked content: {text}");
    Ok(())
}

fn assert_unauthenticated_refused(endpoint: &Endpoint) -> TestResult {
    let initialize =
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }).to_string();
    let wrong = format!("{}x", endpoint.token);
    assert!(
        wrong.len() > endpoint.token.len(),
        "the wrong token extends the real one"
    );
    for (method, path, presented) in [
        ("POST", "/mcp", None),
        ("POST", "/mcp", Some(wrong.as_str())),
        ("GET", "/health", None),
        ("GET", "/events", None),
    ] {
        let call = HttpCall {
            method,
            path,
            token: presented,
            body: &initialize,
        };
        let (status, body) = http(&endpoint.address, &call)?;
        assert_eq!(status, 401, "{method} {path}: {body}");
    }
    Ok(())
}

/// Assert the generated token is a private per-run file inside the private
/// directory named after the socket, so two daemons with different socket
/// names in one directory never share one.
fn assert_generated_token_file(daemon: &Daemon) -> TestResult {
    use std::os::unix::fs::PermissionsExt as _;
    let token_name = daemon.token_file()?;
    let directory = token_name
        .parent()
        .and_then(std::path::Path::file_name)
        .and_then(std::ffi::OsStr::to_str);
    assert_eq!(directory, Some("mnemed.sock.tokens"));
    let name = token_name
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| fail("no token file name"))?;
    let prefix = format!("token-{}-", daemon.child.id());
    assert!(name.starts_with(&prefix), "{name}");
    let mode = std::fs::metadata(token_name)?.permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let directory_mode = std::fs::metadata(daemon.token_file()?.with_file_name(""))?
        .permissions()
        .mode();
    assert_eq!(directory_mode & 0o777, 0o700);
    Ok(())
}

#[test]
fn http_mcp_requires_the_bearer_token_and_stays_in_scope() -> TestResult {
    let vault = Vault::new()?;
    vault.seed()?;
    let http_args = ["--http", "127.0.0.1:0", "--http-scope", CEDAR];
    let daemon = Daemon::start(&vault, &http_args)?;
    let endpoint = daemon.endpoint()?;
    assert_generated_token_file(&daemon)?;
    assert_unauthenticated_refused(&endpoint)?;

    let health = HttpCall {
        method: "GET",
        path: "/health",
        token: Some(&endpoint.token),
        body: "",
    };
    let (status, body) = http(&endpoint.address, &health)?;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body)?,
        serde_json::json!({ "status": "ok" })
    );

    let initialize = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" });
    let initialized = http_mcp(&endpoint, &initialize)?;
    assert_eq!(initialized["result"]["serverInfo"]["name"], "mnemed");
    let listed = http_mcp(
        &endpoint,
        &serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )?;
    let tools = listed["result"]["tools"]
        .as_array()
        .ok_or_else(|| fail(format!("no tools in {listed}")))?;
    assert!(tools.iter().any(|tool| tool["name"] == "mneme_recall"));

    let recall = tool_call(
        3,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "http-recall",
            scope: CEDAR,
            revision: None,
        }),
    );
    assert_recalled(&http_mcp(&endpoint, &recall)?, "http-recall")?;
    // `project:oak` is granted by the session but not bound to HTTP;
    // `project:birch` is granted nowhere. Neither is reachable.
    for (id, scope) in [(4, "project:oak"), (5, "project:birch")] {
        let call = tool_call(
            id,
            "mneme_recall",
            recall_arguments(&Recall {
                id: "cross",
                scope,
                revision: None,
            }),
        );
        assert_refused_tool(&http_mcp(&endpoint, &call)?)?;
    }
    let oak_document = recall_document("project:oak")?;
    let command = tool_call(
        6,
        "mneme_command",
        serde_json::json!({ "document": oak_document }),
    );
    assert_refused_tool(&http_mcp(&endpoint, &command)?)?;
    Ok(())
}

/// A full recall command document in `scope`.
fn recall_document(scope: &str) -> TestResult<serde_json::Value> {
    let (class, local) = scope.split_once(':').ok_or_else(|| fail("scope"))?;
    let class = mneme_core::ScopeClass::parse(class).ok_or_else(|| fail("scope class"))?;
    let scope = mneme_core::ScopeId::new(class, local)?;
    Ok(command(
        "recall",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), scope.to_value()),
            (symbol("query"), mneme_core::Value::string("SQLite")),
            (symbol("at"), mneme_core::Value::string(AT)),
            (symbol("temporal"), mneme_core::Value::symbol("current")),
            (
                symbol("modes"),
                mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
            ),
        ]),
    ))
}

/// The command document `mneme_recall` lowers the pinned `id` recall of
/// [`recall_arguments`] to, for executing it directly on the engine.
fn pinned_recall_document(
    id: &str,
    revision: mneme_core::WorkspaceRevisionId,
) -> serde_json::Value {
    mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            symbol("format"),
            mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
        ),
        (
            symbol("version"),
            mneme_core::Value::integer(mneme_api::COMMAND_VERSION),
        ),
        (symbol("request-id"), mneme_core::Value::string(id)),
        (symbol("operation"), mneme_core::Value::symbol("recall")),
        (
            symbol("payload"),
            mneme_core::Value::symbol_dictionary([
                (symbol("scope"), mneme_core::Value::string(CEDAR)),
                (symbol("query"), mneme_core::Value::string("SQLite")),
                (symbol("at"), mneme_core::Value::string(AT)),
                (symbol("revision"), revision.to_value()),
                (symbol("temporal"), mneme_core::Value::symbol("current")),
                (
                    symbol("modes"),
                    mneme_core::Value::sequence(vec![mneme_core::Value::symbol("lexical")]),
                ),
            ]),
        ),
    ]))
}

/// A server-sent event stream on the daemon's `/events`.
struct EventStream {
    lines: std::io::Lines<std::io::BufReader<std::net::TcpStream>>,
}

impl EventStream {
    fn open(endpoint: &Endpoint) -> TestResult<Self> {
        let mut stream = std::net::TcpStream::connect(&endpoint.address)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        let call = HttpCall {
            method: "GET",
            path: "/events",
            token: Some(&endpoint.token),
            body: "",
        };
        stream.write_all(http_request(&endpoint.address, &call).as_bytes())?;
        let mut lines = std::io::BufReader::new(stream).lines();
        let status = lines.next().ok_or_else(|| fail("no status line"))??;
        assert!(status.starts_with("HTTP/1.1 200"), "{status}");
        Ok(Self { lines })
    }

    /// The data of the next event named `name`.
    fn next(&mut self, name: &str) -> TestResult<serde_json::Value> {
        let marker = format!("event: {name}");
        loop {
            let line = self
                .lines
                .next()
                .ok_or_else(|| fail("event stream ended"))??;
            if line == marker {
                let data = self
                    .lines
                    .next()
                    .ok_or_else(|| fail("event without data"))??;
                let data = data
                    .strip_prefix("data: ")
                    .ok_or_else(|| fail(data.clone()))?;
                return Ok(serde_json::from_str(data)?);
            }
        }
    }
}

/// The daemon guarantees that an invalidation for every state a response can
/// reflect is *enqueued* to every subscriber before that response is
/// written; delivery to a subscriber is asynchronous, so this test checks
/// that the event exists and carries the new generation, not that it arrives
/// before the response on another connection.
#[test]
fn erasure_barrier_invalidates_warm_reads_and_publishes_its_event() -> TestResult {
    let vault = Vault::new()?;
    let recorded = vault.seed()?;
    let daemon = Daemon::start(&vault, &["--http", "127.0.0.1:0", "--http-scope", CEDAR])?;
    let endpoint = daemon.endpoint()?;
    let mut events = EventStream::open(&endpoint)?;
    let ready = events.next("ready")?;
    let pinned = tool_call(
        1,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "pinned",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    assert_recalled(&http_mcp(&endpoint, &pinned)?, "pinned")?;
    let cold = daemon_status(&vault.socket)?;
    assert_recalled(&http_mcp(&endpoint, &pinned)?, "pinned")?;
    let warm = daemon_status(&vault.socket)?;
    assert_eq!(
        counter(&warm, "warmHits")?,
        counter(&cold, "warmHits")?.saturating_add(1)
    );

    // Erase out of band, behind the daemon's back: the next read must notice
    // the barrier authoritatively rather than serve its warm answer.
    let forgotten = vault.direct(&forget_source(recorded)?)?;
    assert!(forgotten.ok, "forget failed: {:?}", forgotten.value);
    let (is_error, text) = tool_output(&http_mcp(&endpoint, &pinned)?)?;
    assert!(is_error, "a forgotten revision was served: {text}");
    assert!(
        !text.contains("SQLite"),
        "forgotten content was served: {text}"
    );

    let invalidated = events.next("invalidate")?;
    assert_eq!(invalidated["barrier"], true, "{invalidated}");
    let before = counter(&ready["state"], "generation")?;
    assert!(counter(&invalidated["state"], "generation")? > before);
    let after = daemon_status(&vault.socket)?;
    assert_eq!(counter(&after, "warmHits")?, counter(&warm, "warmHits")?);
    assert_eq!(
        after["state"]["generation"],
        invalidated["state"]["generation"]
    );
    Ok(())
}

/// Start `mneme daemon proxy` writing to `stdout`, feed it `input` lines,
/// and wait for it to exit.
fn drive_proxy(
    args: &[&str],
    stdout: std::process::Stdio,
    input: &[serde_json::Value],
) -> TestResult<std::process::Output> {
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["daemon", "proxy"])
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(stdout)
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or_else(|| fail("no proxy stdin"))?;
    for message in input {
        writeln!(stdin, "{message}")?;
    }
    drop(stdin);
    Ok(child.wait_with_output()?)
}

/// Every reply line `reader` yields until it closes, read on a thread of its
/// own while the proxy runs.
fn read_replies(
    mut reader: impl std::io::Read + Send + 'static,
) -> std::thread::JoinHandle<TestResult<Vec<serde_json::Value>>> {
    std::thread::spawn(move || {
        let mut text = String::new();
        reader.read_to_string(&mut text)?;
        let mut replies = Vec::with_capacity(text.lines().count());
        for line in text.lines() {
            replies.push(serde_json::from_str(line)?);
        }
        Ok(replies)
    })
}

/// Run the proxy over `input` with `stdout` and the `reader` it feeds; its
/// replies.
fn run_proxy_with(
    args: &[&str],
    input: &[serde_json::Value],
    (reader, stdout): (impl std::io::Read + Send + 'static, std::process::Stdio),
) -> TestResult<Vec<serde_json::Value>> {
    let replies = read_replies(reader);
    let output = drive_proxy(args, stdout, input)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "proxy failed: {stderr}");
    replies
        .join()
        .map_err(|_| fail("the reply reader stopped"))?
}

/// Run `mneme daemon proxy` over `input` lines with stdout on a pipe.
fn run_proxy(args: &[&str], input: &[serde_json::Value]) -> TestResult<Vec<serde_json::Value>> {
    let (reader, writer) = std::io::pipe()?;
    run_proxy_with(args, input, (reader, writer.into()))
}

/// Run `mneme daemon proxy` over `input` lines with stdout on a socket.
fn run_proxy_on_socket(
    args: &[&str],
    input: &[serde_json::Value],
) -> TestResult<Vec<serde_json::Value>> {
    let (near, far) = std::os::unix::net::UnixStream::pair()?;
    let stdout = std::process::Stdio::from(std::os::fd::OwnedFd::from(far));
    run_proxy_with(args, input, (near, stdout))
}

#[test]
fn stdio_proxy_forwards_to_the_running_daemon_within_its_scope() -> TestResult {
    let vault = Vault::new()?;
    let recorded = vault.seed()?;
    let daemon = Daemon::start(&vault, &[])?;
    let socket = vault.socket_arg()?;
    let recall = tool_call(
        7,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "proxy",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let direct = socket_mcp(&vault.socket, CEDAR, &recall)?;
    let initialize = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" });
    let notification =
        serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let widened = tool_call(
        8,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "wide",
            scope: "project:oak",
            revision: None,
        }),
    );
    let replies = run_proxy(
        &["--socket", socket, "--scope", CEDAR],
        &[initialize, recall.clone(), notification, widened],
    )?;
    assert_eq!(replies.len(), 3, "{replies:?}");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "mnemed");
    assert_eq!(replies[1], direct);
    assert_recalled(&replies[1], "proxy")?;
    assert_refused_tool(&replies[2])?;

    let ungranted = run_proxy(
        &["--socket", socket, "--scope", "project:birch"],
        std::slice::from_ref(&recall),
    )?;
    assert_eq!(ungranted[0]["id"], 7);
    assert_eq!(
        ungranted[0]["error"]["message"],
        "scope is not granted to this session"
    );

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["daemon", "status", "--socket", socket])
        .output()?;
    assert!(status.status.success());
    let reported: serde_json::Value = serde_json::from_slice(&status.stdout)?;
    assert_eq!(status_revision(&reported)?, recorded);

    // With no daemon listening, the embedded fallback answers identically
    // on a socket, where its fenced reply can be sent without blocking.
    drop(daemon);
    let session = vault.session_arg()?;
    let fallback = [
        "--socket",
        socket,
        "--scope",
        CEDAR,
        "--fallback-embedded",
        "--session",
        session,
    ];
    let embedded = run_proxy_on_socket(&fallback, &[recall])?;
    assert_eq!(embedded, vec![direct]);
    Ok(())
}

#[test]
fn a_fenced_embedded_reply_is_refused_on_a_pipe_without_touching_its_flags() -> TestResult {
    let vault = Vault::new()?;
    let recorded = vault.seed()?;
    let recall = tool_call(
        7,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "pipe",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let fallback = [
        "--socket",
        vault.socket_arg()?,
        "--scope",
        CEDAR,
        "--fallback-embedded",
        "--session",
        vault.session_arg()?,
    ];
    let (reader, writer) = std::io::pipe()?;
    // Another description holder of the same pipe, as a sibling process
    // sharing the proxy's stdout would be.
    let shared = writer.try_clone()?;
    let replies = read_replies(reader);
    let output = drive_proxy(&fallback, writer.into(), &[recall])?;
    let flags = rustix::fs::fcntl_getfl(&shared)?;
    drop(shared);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "a fenced reply was written to a pipe"
    );
    assert!(stderr.contains("needs a socket"), "{stderr}");
    assert!(
        !flags.contains(rustix::fs::OFlags::NONBLOCK),
        "the shared pipe was left non-blocking"
    );
    let written = replies
        .join()
        .map_err(|_| fail("the reply reader stopped"))??;
    assert!(written.is_empty(), "{written:?}");
    Ok(())
}

fn system_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

/// A pinned recall answered twice, the second time warm; the daemon status
/// after the warm hit.
fn warm_pinned(
    vault: &Vault,
    call: &serde_json::Value,
    expected: &str,
) -> TestResult<serde_json::Value> {
    assert_recalled(&socket_mcp(&vault.socket, CEDAR, call)?, expected)?;
    let cold = daemon_status(&vault.socket)?;
    assert_recalled(&socket_mcp(&vault.socket, CEDAR, call)?, expected)?;
    let warm = daemon_status(&vault.socket)?;
    assert_eq!(
        counter(&warm, "warmHits")?,
        counter(&cold, "warmHits")?.saturating_add(1)
    );
    Ok(warm)
}

/// A pinned recall in an encrypted scope answered twice, both times
/// computed: no warm hit, nothing cached; the daemon status after both.
fn cold_pinned(
    vault: &Vault,
    call: &serde_json::Value,
    expected: &str,
) -> TestResult<serde_json::Value> {
    let before = daemon_status(&vault.socket)?;
    for _ in 0..2 {
        assert_recalled(&socket_mcp(&vault.socket, CEDAR, call)?, expected)?;
    }
    let after = daemon_status(&vault.socket)?;
    assert_eq!(
        counter(&after, "warmHits")?,
        counter(&before, "warmHits")?,
        "encrypted content was served warm"
    );
    assert_eq!(counter(&after, "warmEntries")?, 0, "{after}");
    assert_eq!(after["state"]["encrypted"], true, "{after}");
    Ok(after)
}

#[test]
fn restore_pending_refuses_a_warm_answer_with_the_engine_denial() -> TestResult {
    let vault = Vault::new()?;
    let recorded = vault.seed()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let pinned = tool_call(
        1,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "restore",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let warm = warm_pinned(&vault, &pinned, "restore")?;
    assert!(counter(&warm, "warmEntries")? >= 1, "{warm}");

    // A restore marks the workspace pending without moving its revision or
    // generation; the warm answer must not outlive it.
    drop(mneme_store::Workspace::open_restored(
        &vault.root,
        system_config(),
    )?);
    let (is_error, text) = tool_output(&socket_mcp(&vault.socket, CEDAR, &pinned)?)?;
    assert!(is_error, "a restore-pending workspace was served: {text}");
    assert_eq!(error_code(&text)?.as_deref(), Some("denied"), "{text}");
    assert!(!text.contains("SQLite"), "content was served: {text}");
    let after = daemon_status(&vault.socket)?;
    assert_eq!(counter(&after, "warmHits")?, counter(&warm, "warmHits")?);
    assert_eq!(counter(&after, "warmEntries")?, 0);
    assert_eq!(after["state"]["restorePending"], true, "{after}");
    Ok(())
}

/// Puncture every key slot the fixture's encrypted payloads can occupy.
fn puncture_every_slot(vault: &Vault) -> TestResult {
    let mut workspace = mneme_store::Workspace::open(&vault.root, system_config())?;
    let generation = workspace.eligibility_generation()?;
    for key_slot in 0..32 {
        workspace.apply_key_puncture_barrier(&mneme_store::KeyPunctureBarrier {
            scope: scope()?,
            key_slot,
            generation,
            digest: None,
            signer_key_id: None,
            signature_hex: None,
        })?;
    }
    Ok(())
}

#[test]
fn key_puncture_withholds_punctured_content_without_a_generation_change() -> TestResult {
    let vault = Vault::new()?;
    // An encrypted scope, so a puncture destroys the keys its payloads need.
    mneme_store::Workspace::open(&vault.root, system_config())?
        .enable_scope_encryption(&scope()?)?;
    let recorded = vault.seed()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let pinned = tool_call(
        1,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "puncture",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let warm = cold_pinned(&vault, &pinned, "puncture")?;
    puncture_every_slot(&vault)?;

    let (is_error, text) = tool_output(&socket_mcp(&vault.socket, CEDAR, &pinned)?)?;
    assert!(is_error, "a punctured payload was answered: {text}");
    assert!(
        !text.contains("SQLite"),
        "punctured content was served: {text}"
    );
    let after = daemon_status(&vault.socket)?;
    assert_eq!(
        counter(&after, "warmHits")?,
        counter(&warm, "warmHits")?,
        "a punctured scope's content was served warm"
    );
    assert_eq!(after["state"]["generation"], warm["state"]["generation"]);
    assert_ne!(after["state"]["custody"], warm["state"]["custody"]);
    assert!(counter(&after, "invalidations")? > counter(&warm, "invalidations")?);
    Ok(())
}

/// Open one Unix-socket subscription; its reader and first frame.
fn socket_subscribe(
    socket: &std::path::Path,
    scope: Option<&str>,
) -> TestResult<(
    std::io::BufReader<std::os::unix::net::UnixStream>,
    serde_json::Value,
)> {
    let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    let mut frame = serde_json::json!({ "v": 1, "op": "subscribe" });
    if let (Some(object), Some(scope)) = (frame.as_object_mut(), scope) {
        object.insert("scope".to_owned(), scope.into());
    }
    writeln!(stream, "{frame}")?;
    let mut reader = std::io::BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let first = serde_json::from_str(&line)?;
    Ok((reader, first))
}

#[test]
fn subscriptions_need_a_live_grant_and_free_their_slot_when_the_peer_leaves() -> TestResult {
    let vault = Vault::new()?;
    let _daemon = Daemon::start(&vault, &[])?;
    for scope in [None, Some("project:birch")] {
        let (_, refused) = socket_subscribe(&vault.socket, scope)?;
        assert_eq!(refused["ok"], false, "{refused}");
    }

    // Fill the registry, then leave without a word on an idle workspace.
    let mut held = Vec::with_capacity(64);
    for _ in 0..64 {
        let (reader, ready) = socket_subscribe(&vault.socket, Some(CEDAR))?;
        assert_eq!(ready["event"]["kind"], "ready", "{ready}");
        held.push(reader);
    }
    drop(held);
    let mut admitted = None;
    for _ in 0..100 {
        // Until the departed peers' slots are released, the daemon may
        // refuse and close before this request is even written.
        if let Ok((reader, first)) = socket_subscribe(&vault.socket, Some(CEDAR))
            && first["ok"] == true
        {
            admitted = Some(reader);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let mut reader = admitted.ok_or_else(|| fail("departed subscribers were never released"))?;

    // Revoking the grant ends the live subscription.
    std::fs::write(
        &vault.session,
        serde_json::to_vec(&serde_json::json!({
            "principal": "daemon-agent",
            "workspace_root": vault.root,
            "scopes": ["project:oak"],
        }))?,
    )?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(fail("subscription closed without a reason"));
        }
        let frame: serde_json::Value = serde_json::from_str(&line)?;
        if frame["ok"] == false {
            assert_eq!(frame["error"], "scope is no longer granted to this session");
            return Ok(());
        }
    }
}

#[test]
fn http_refuses_foreign_hosts_and_malformed_or_duplicate_origins() -> TestResult {
    let vault = Vault::new()?;
    let daemon = Daemon::start(&vault, &["--http", "127.0.0.1:0", "--http-scope", CEDAR])?;
    let endpoint = daemon.endpoint()?;
    let port = endpoint
        .address
        .rsplit_once(':')
        .map(|(_, port)| port.to_owned())
        .ok_or_else(|| fail("no port"))?;
    let address = endpoint.address.as_str();
    let localhost = format!("localhost:{port}");
    let foreign = format!("rebound.example:{port}");
    let duplicate_host = format!("Host: {address}\r\n");
    let cases = [
        (address, "", 200),
        (localhost.as_str(), "", 200),
        ("127.0.0.1", "", 421),
        (foreign.as_str(), "", 421),
        ("127.0.0.1:1", "", 421),
        (address, duplicate_host.as_str(), 421),
        (address, "Origin: http://[::1]\r\n", 200),
        (address, "Origin: http://localhost:5173\r\n", 200),
        (address, "Origin: null\r\n", 403),
        (address, "Origin: http://127.0.0.1:99999\r\n", 403),
        (address, "Origin: http://localhost.rebound.example\r\n", 403),
        (address, "Origin: http://[::1\r\n", 403),
        (
            address,
            "Origin: http://127.0.0.1\r\nOrigin: http://127.0.0.1\r\n",
            403,
        ),
    ];
    for (host, extra, expected) in cases {
        let request = format!(
            "GET /health HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\n{extra}Connection: close\r\n\r\n",
            endpoint.token
        );
        let (status, body) = raw_http(address.parse()?, &request)?;
        assert_eq!(status, expected, "Host {host} with {extra:?}: {body}");
    }
    Ok(())
}

/// Run `mnemed serve` expecting it to refuse to start; its diagnostics.
fn refused_start(vault: &Vault, extra: &[&str]) -> TestResult<String> {
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_mnemed"))
        .args(["serve", "--session", vault.session_arg()?])
        .args(["--socket", vault.socket_arg()?])
        .args(extra)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| fail("no daemon stdout"))?;
    let mut line = String::new();
    std::io::BufReader::new(stdout).read_line(&mut line)?;
    if !line.is_empty() {
        child.kill()?;
        child.wait()?;
        return Err(fail(format!("the daemon started: {line}")));
    }
    assert!(
        line.is_empty(),
        "the refused daemon announced no readiness line"
    );
    let output = child.wait_with_output()?;
    assert!(!output.status.success());
    Ok(String::from_utf8(output.stderr)?)
}

#[test]
fn operator_token_file_must_be_a_private_regular_file_and_never_a_symlink() -> TestResult {
    use std::os::unix::fs::PermissionsExt as _;
    let vault = Vault::new()?;
    let directory = vault
        .session
        .parent()
        .ok_or_else(|| fail("no vault directory"))?;
    let token = directory.join("operator.token");
    std::fs::write(&token, "0123456789abcdef0123456789abcdef01234567\n")?;
    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o600))?;
    let link = directory.join("operator.link");
    std::os::unix::fs::symlink(&token, &link)?;
    let http = |path: &std::path::Path| -> TestResult<Vec<String>> {
        let path = path
            .to_str()
            .ok_or_else(|| fail("token path is not UTF-8"))?;
        Ok([
            "--http",
            "127.0.0.1:0",
            "--http-scope",
            CEDAR,
            "--token-file",
            path,
        ]
        .map(str::to_owned)
        .to_vec())
    };
    for path in [link.as_path(), directory] {
        let owned = http(path)?;
        let borrowed: Vec<&str> = owned.iter().map(String::as_str).collect();
        let diagnostics = refused_start(&vault, &borrowed)?;
        assert!(diagnostics.contains("token file"), "{diagnostics}");
    }
    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o640))?;
    let owned = http(&token)?;
    let borrowed: Vec<&str> = owned.iter().map(String::as_str).collect();
    let diagnostics = refused_start(&vault, &borrowed)?;
    assert!(diagnostics.contains("group or others"), "{diagnostics}");

    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o600))?;
    let daemon = Daemon::start(&vault, &borrowed)?;
    assert_eq!(
        daemon.endpoint()?.token,
        "0123456789abcdef0123456789abcdef01234567"
    );
    Ok(())
}

/// Remove every payload file under the workspace's `blobs` directory, leaving
/// the ledger untouched; how many were removed.
fn remove_payloads(root: &std::path::Path) -> TestResult<u32> {
    let mut removed = 0_u32;
    let mut directories = vec![root.join("blobs")];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let path = entry?.path();
            if std::fs::symlink_metadata(&path)?.is_dir() {
                directories.push(path);
            } else {
                std::fs::remove_file(&path)?;
                removed = removed.saturating_add(1);
            }
        }
    }
    Ok(removed)
}

#[test]
fn a_payload_removed_behind_the_ledger_refuses_the_next_warm_read() -> TestResult {
    let vault = Vault::new()?;
    let recorded = vault.seed()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let pinned = tool_call(
        1,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "payload",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let warm = warm_pinned(&vault, &pinned, "payload")?;
    assert!(
        remove_payloads(&vault.root)? > 0,
        "the fixture wrote no payload"
    );

    let (is_error, text) = tool_output(&socket_mcp(&vault.socket, CEDAR, &pinned)?)?;
    assert!(is_error, "a warm answer outlived its payload: {text}");
    assert!(!text.contains("SQLite"), "stale content was served: {text}");
    let after = daemon_status(&vault.socket)?;
    assert_eq!(counter(&after, "warmHits")?, counter(&warm, "warmHits")?);
    assert_eq!(after["state"], warm["state"], "the ledger moved");
    Ok(())
}

/// Every frame a subscription sends until the daemon closes it.
fn frames_until_closed(
    reader: &mut std::io::BufReader<std::os::unix::net::UnixStream>,
) -> TestResult<Vec<serde_json::Value>> {
    // A subscription in these tests ends within a handful of frames.
    let mut frames = Vec::with_capacity(8);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(frames);
        }
        frames.push(serde_json::from_str(&line)?);
    }
}

/// Rewrite the session so it no longer grants `project:cedar`.
fn revoke_cedar(vault: &Vault) -> TestResult {
    std::fs::write(
        &vault.session,
        serde_json::to_vec(&serde_json::json!({
            "principal": "daemon-agent",
            "workspace_root": vault.root,
            "scopes": ["project:oak"],
        }))?,
    )?;
    Ok(())
}

#[test]
fn a_revoked_subscription_ends_without_one_more_event() -> TestResult {
    let vault = Vault::new()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let (mut reader, ready) = socket_subscribe(&vault.socket, Some(CEDAR))?;
    assert_eq!(ready["event"]["kind"], "ready", "{ready}");
    // Revoking also moves the custody digest, whose invalidation the daemon
    // publishes within one watch interval: it must never reach this peer.
    revoke_cedar(&vault)?;
    let frames = frames_until_closed(&mut reader)?;
    let escaped: Vec<&serde_json::Value> = frames
        .iter()
        .filter(|frame| frame["event"]["kind"] == "invalidate")
        .collect();
    assert_eq!(
        escaped.len(),
        0,
        "events escaped after revocation: {frames:?}"
    );
    let last = frames.last().ok_or_else(|| fail("no closing frame"))?;
    assert_eq!(last["error"], "scope is no longer granted to this session");
    Ok(())
}

#[test]
fn a_subscriber_that_closed_its_write_half_still_receives_events() -> TestResult {
    let vault = Vault::new()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let (mut reader, ready) = socket_subscribe(&vault.socket, Some(CEDAR))?;
    assert_eq!(ready["event"]["kind"], "ready", "{ready}");
    reader.get_ref().shutdown(std::net::Shutdown::Write)?;
    // Past a liveness tick, where a read-half probe would have ended it.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    vault.seed()?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(fail("the half-closed subscription was ended"));
        }
        let frame: serde_json::Value = serde_json::from_str(&line)?;
        if frame["event"]["kind"] == "invalidate" {
            return Ok(());
        }
    }
}

/// The vault's private socket directory, created as the daemon would.
fn socket_directory(vault: &Vault) -> TestResult<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt as _;
    let directory = vault
        .socket
        .parent()
        .ok_or_else(|| fail("no socket directory"))?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    Ok(directory.to_path_buf())
}

#[test]
fn startup_never_truncates_the_lock_file_or_touches_another_token() -> TestResult {
    use std::os::unix::fs::DirBuilderExt as _;
    let vault = Vault::new()?;
    let directory = socket_directory(&vault)?;
    let lock = directory.join("mnemed.sock.lock");
    std::fs::write(&lock, "operator notes\n")?;
    let tokens = directory.join("mnemed.sock.tokens");
    std::fs::DirBuilder::new().mode(0o700).create(&tokens)?;
    let operator = tokens.join("operator.txt");
    std::fs::write(&operator, "operator token\n")?;
    let http_args = ["--http", "127.0.0.1:0", "--http-scope", CEDAR];
    let first = Daemon::start(&vault, &http_args)?;
    let stale = first.token_file()?;
    assert_ne!(stale, operator);
    assert_eq!(std::fs::read_to_string(&lock)?, "operator notes\n");
    // Killed outright: nothing removes its token file.
    drop(first);

    let second = Daemon::start(&vault, &http_args)?;
    assert_ne!(second.token_file()?, stale, "a restart reused a token name");
    let endpoint = second.endpoint()?;
    let health = HttpCall {
        method: "GET",
        path: "/health",
        token: Some(&endpoint.token),
        body: "",
    };
    let (status, body) = http(&endpoint.address, &health)?;
    assert_eq!(status, 200, "{body}");
    assert_eq!(std::fs::read_to_string(&lock)?, "operator notes\n");
    assert_eq!(std::fs::read_to_string(&operator)?, "operator token\n");
    assert!(stale.exists(), "a restart removed another run's token file");
    Ok(())
}

#[test]
fn startup_refuses_a_socket_a_live_service_listens_on() -> TestResult {
    use std::os::unix::fs::FileTypeExt as _;
    let vault = Vault::new()?;
    socket_directory(&vault)?;
    let service = std::os::unix::net::UnixListener::bind(&vault.socket)?;
    let diagnostics = refused_start(&vault, &[])?;
    assert!(diagnostics.contains("address in use"), "{diagnostics}");
    let kind = std::fs::symlink_metadata(&vault.socket)?.file_type();
    assert!(kind.is_socket(), "the live service's socket was removed");
    let reached = std::os::unix::net::UnixStream::connect(&vault.socket);
    assert!(
        reached.is_ok(),
        "the live service no longer listens: {reached:?}"
    );
    drop(service);
    Ok(())
}

/// Remove every key-tree database behind the ledger; how many were removed.
fn remove_key_trees(root: &std::path::Path) -> TestResult<u32> {
    let mut removed = 0_u32;
    for entry in std::fs::read_dir(root.join("keytree"))? {
        let path = entry?.path();
        if path.extension().and_then(std::ffi::OsStr::to_str) == Some("db") {
            std::fs::remove_file(&path)?;
            removed = removed.saturating_add(1);
        }
    }
    Ok(removed)
}

#[test]
fn a_key_tree_removed_behind_the_ledger_refuses_the_next_encrypted_read() -> TestResult {
    let vault = Vault::new()?;
    mneme_store::Workspace::open(&vault.root, system_config())?
        .enable_scope_encryption(&scope()?)?;
    let recorded = vault.seed()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let pinned = tool_call(
        1,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "keytree",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let warm = cold_pinned(&vault, &pinned, "keytree")?;
    let removed = remove_key_trees(&vault.root)?;
    assert!(removed > 0, "the encrypted scope has no key tree");

    let (is_error, text) = tool_output(&socket_mcp(&vault.socket, CEDAR, &pinned)?)?;
    assert!(is_error, "plaintext outlived its key tree: {text}");
    assert!(
        !text.contains("SQLite"),
        "erased content was served: {text}"
    );
    // The daemon answers with exactly the engine's own refusal of the
    // undecryptable payload for the identical revision-pinned command.
    let engine = vault.direct(&pinned_recall_document("keytree", recorded))?;
    assert!(!engine.ok, "the engine decrypted without its key tree");
    let served = mneme_core::decode_document(&text).map_err(|error| fail(format!("{error:?}")))?;
    let refusal = field(&engine.value, "error").ok_or_else(|| fail("no engine error"))?;
    assert_eq!(field(&served, "error"), Some(refusal), "{text}");
    let after = daemon_status(&vault.socket)?;
    assert_eq!(counter(&after, "warmEntries")?, 0, "{after}");
    assert_eq!(counter(&after, "warmHits")?, 0, "{after}");
    assert_eq!(after["state"], warm["state"], "the ledger moved");
    Ok(())
}

#[test]
fn an_added_file_or_symlink_under_blobs_defeats_warm_reuse() -> TestResult {
    let vault = Vault::new()?;
    let recorded = vault.seed()?;
    let _daemon = Daemon::start(&vault, &[])?;
    let pinned = tool_call(
        1,
        "mneme_recall",
        recall_arguments(&Recall {
            id: "manifest",
            scope: CEDAR,
            revision: Some(recorded),
        }),
    );
    let warm = warm_pinned(&vault, &pinned, "manifest")?;
    let blobs = vault.root.join("blobs");
    std::fs::write(blobs.join("added"), b"not a payload")?;
    assert_recalled(&socket_mcp(&vault.socket, CEDAR, &pinned)?, "manifest")?;
    let added = daemon_status(&vault.socket)?;
    let hits = counter(&warm, "warmHits")?;
    assert_eq!(
        counter(&added, "warmHits")?,
        hits,
        "served warm past an added file"
    );

    std::os::unix::fs::symlink(blobs.join("added"), blobs.join("link"))?;
    for _ in 0..2 {
        assert_recalled(&socket_mcp(&vault.socket, CEDAR, &pinned)?, "manifest")?;
    }
    let linked = daemon_status(&vault.socket)?;
    assert_eq!(
        counter(&linked, "warmHits")?,
        hits,
        "served warm past a symlink"
    );
    assert_eq!(
        counter(&linked, "warmEntries")?,
        0,
        "a symlinked manifest was cached"
    );
    Ok(())
}

#[test]
fn http_refuses_malformed_header_syntax_instead_of_normalizing_it() -> TestResult {
    let vault = Vault::new()?;
    let daemon = Daemon::start(&vault, &["--http", "127.0.0.1:0", "--http-scope", CEDAR])?;
    let endpoint = daemon.endpoint()?;
    let address = endpoint.address.as_str();
    let bearer = format!("Authorization: Bearer {}", endpoint.token);
    let cases = [
        (format!("Host : {address}\r\n{bearer}\r\n"), 400),
        (format!("Host:\u{b}{address}\r\n{bearer}\r\n"), 400),
        (format!("Host: {address}\u{a0}\r\n{bearer}\r\n"), 421),
        (format!("Host: {address}\r\n{bearer}\u{a0}\r\n"), 401),
        (format!("Host: {address} \t\r\n{bearer}\t\r\n"), 200),
    ];
    for (headers, expected) in cases {
        let request = format!("GET /health HTTP/1.1\r\n{headers}Connection: close\r\n\r\n");
        let (status, body) = raw_http(address.parse()?, &request)?;
        assert_eq!(status, expected, "{headers:?}: {body}");
    }
    Ok(())
}
