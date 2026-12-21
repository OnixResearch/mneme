//! Subprocess tests for `mneme sync doctor`, the private-only relay policy,
//! and key-admission policy checks.

use std::io::{Read as _, Write as _};

/// The relay probe's RFC 6455 key and accept derivation, compiled into this
/// test so the mock relay answers each request's own key.
#[path = "../../src/synccmd/websocket.rs"]
mod websocket;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Note text that must never appear in a doctor report.
const SECRET: &str = "orchid-ledger-SECRET-7f3a9c plaintext that must stay inside the vault";

fn repository() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .current_dir(repository())
        .output()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn succeed(args: &[&str]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let output = mneme(args)?;
    assert!(
        output.status.success(),
        "{args:?} failed: {}",
        text(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn refuse(args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = mneme(args)?;
    assert!(!output.status.success(), "{args:?} must be refused");
    Ok(text(&output.stderr))
}

fn path_str(path: &std::path::Path) -> Result<&str, Box<dyn std::error::Error>> {
    Ok(path.to_str().ok_or("non-UTF-8 temporary path")?)
}

fn init_workspace(root: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    let init = succeed(&["workspace", "init", path_str(root)?])?;
    Ok(init["revision"].as_str().ok_or("init revision")?.to_owned())
}

/// A workspace holding a committed note whose text carries [`SECRET`].
fn init_secret_workspace(root: &std::path::Path) -> TestResult {
    let revision = init_workspace(root)?;
    assert!(!revision.is_empty(), "init reported no revision");
    let docs = root.join("working/docs");
    std::fs::create_dir_all(&docs)?;
    let note = format!(
        "= Vault note\n\n{}\n\n{SECRET}\n",
        mneme_core::fixtures::ASSERTED_SENTENCE
    );
    assert!(note.contains(SECRET), "the note must carry the secret");
    std::fs::write(docs.join("vault-note.adoc"), note)?;
    succeed(&[
        "document",
        "import",
        path_str(root)?,
        "docs/vault-note.adoc",
        "--scope",
        "project:cedar",
        "--actor",
        "doctor-author",
        "--idempotency-key",
        "sync-doctor-note",
    ])?;
    Ok(())
}

fn node_id(root: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    let identity = succeed(&["sync", "identity", path_str(root)?])?;
    Ok(identity["nodeId"].as_str().ok_or("nodeId")?.to_owned())
}

/// A loopback TCP port nothing listens on.
fn closed_port() -> Result<u16, Box<dyn std::error::Error>> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

/// A loopback UDP address nothing answers on.
fn silent_udp_addr() -> Result<String, Box<dyn std::error::Error>> {
    let socket = std::net::UdpSocket::bind("127.0.0.1:0")?;
    let addr = socket.local_addr()?;
    drop(socket);
    Ok(addr.to_string())
}

fn assert_no_plaintext(output: &str) {
    assert!(!output.contains(SECRET), "doctor leaked note text");
    assert!(!output.contains("orchid-ledger"), "doctor leaked note text");
    assert!(
        !output.contains(mneme_core::fixtures::ASSERTED_SENTENCE),
        "doctor leaked fixture text"
    );
}

fn trimmed(value: &serde_json::Value) -> Option<&str> {
    value.as_str().map(|url| url.trim_end_matches('/'))
}

/// How a test [`Listener`] answers one accepted connection. It may keep
/// the stream in `held` (whose capacity bounds it) to hold it open.
type Answer = fn(std::net::TcpStream, &mut Vec<std::net::TcpStream>);

/// Most connections a stalling listener holds open.
const MAX_HELD: usize = 16;

/// Accept TCP, then hang up without a word.
fn answer_hang_up(_stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {}

/// Accept TCP and never send anything, holding the connection open.
fn answer_stall(stream: std::net::TcpStream, held: &mut Vec<std::net::TcpStream>) {
    if held.len() < held.capacity() {
        held.push(stream);
    }
}

/// Answer every request the way an Iroh relay answers `GET /ping`: `200 OK`
/// with `Access-Control-Allow-Origin: *`. A WebSocket upgrade gets the same
/// `200`, as from a proxy whose relay upstream is broken.
fn answer_ping_only(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    respond(stream, None);
}

/// Answer `/ping` like [`answer_ping_only`] and accept the relay's WebSocket
/// upgrade with `101 Switching Protocols` the way an Iroh relay does, the
/// accept derived from the request's own key.
fn answer_relay(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    respond(stream, Some(UpgradeAnswer::SOUND));
}

/// Accept the upgrade selecting a relay protocol version nobody offered.
fn answer_unsupported_version(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        protocol: "iroh-relay-v99",
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade with an accept value derived from another key, as a
/// cached or replayed answer would carry.
fn answer_wrong_accept(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        stale_key: Some("c29tZSBvdGhlciBub25jZQ=="),
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade without an `Upgrade` header.
fn answer_without_upgrade(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        has_upgrade_header: false,
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade without a `Connection` header.
fn answer_without_connection(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        has_connection_header: false,
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade with an offered protocol, then repeat the field with
/// one nobody offered, which Iroh's client, reading the last copy, refuses.
fn answer_repeated_protocol(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        extra: "Sec-WebSocket-Protocol: iroh-relay-v99\r\n",
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade with the right accept value, then repeat the field
/// with another one.
fn answer_repeated_accept(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        extra: "Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n",
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade selecting a WebSocket extension the probe never
/// offered.
fn answer_unoffered_extension(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        extra: "Sec-WebSocket-Extensions: permessage-deflate\r\n",
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Header fields in a sound upgrade answer before any filler.
const SOUND_ANSWER_HEADERS: u8 = 4;
/// Most header fields Iroh's relay client parses in an upgrade answer.
const RELAY_CLIENT_HEADER_SLOTS: u8 = 25;

/// Accept the upgrade soundly with exactly as many header fields as Iroh's
/// relay client parses.
fn answer_at_header_limit(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        filler: RELAY_CLIENT_HEADER_SLOTS - SOUND_ANSWER_HEADERS,
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// Accept the upgrade soundly but with one header field more than Iroh's
/// relay client parses, as a proxy adding metadata headers might.
fn answer_past_header_limit(stream: std::net::TcpStream, _held: &mut Vec<std::net::TcpStream>) {
    let answer = UpgradeAnswer {
        filler: RELAY_CLIENT_HEADER_SLOTS - SOUND_ANSWER_HEADERS + 1,
        ..UpgradeAnswer::SOUND
    };
    respond(stream, Some(answer));
}

/// The `/ping` answer of an Iroh relay.
const PING_OK: &str = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// The shape of a mock relay's `101` answer to a WebSocket upgrade.
#[derive(Clone, Copy)]
struct UpgradeAnswer {
    /// The `Sec-WebSocket-Protocol` it selects.
    protocol: &'static str,
    /// A key to derive `Sec-WebSocket-Accept` from instead of the request's.
    stale_key: Option<&'static str>,
    /// Whether it sends `Upgrade: websocket`.
    has_upgrade_header: bool,
    /// Whether it sends a `Connection` header listing `Upgrade`.
    has_connection_header: bool,
    /// Raw header lines sent after the sound ones.
    extra: &'static str,
    /// How many `X-Filler-<n>` metadata header fields it adds.
    filler: u8,
}

impl UpgradeAnswer {
    /// The answer an Iroh relay sends.
    const SOUND: Self = Self {
        protocol: "iroh-relay-v2",
        stale_key: None,
        has_upgrade_header: true,
        has_connection_header: true,
        extra: "",
        filler: 0,
    };
}

/// The `Sec-WebSocket-Key` of an upgrade `request`, or `""` when it has
/// none.
fn request_key(request: &str) -> &str {
    request
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("sec-websocket-key"))
        .map(|(_, value)| value.trim())
        .unwrap_or_default()
}

/// The `101` answer to an upgrade `request` shaped by `answer`. The accept
/// value is derived from the request's own `Sec-WebSocket-Key` unless the
/// answer is stale, and `Connection` lists `upgrade` among other tokens, as
/// RFC 6455 allows.
fn upgrade_answer(request: &str, answer: UpgradeAnswer) -> String {
    let key = request_key(request);
    // The probe's key is a fresh 16-byte nonce: 24 base64 characters.
    assert_eq!(key.len(), 24, "the relay probe sent no 16-byte nonce key");
    assert_ne!(Some(key), answer.stale_key, "the probe reused a fixed key");
    let accept = websocket::accept_for(answer.stale_key.unwrap_or(key));
    let mut head = String::from("HTTP/1.1 101 Switching Protocols\r\n");
    if answer.has_upgrade_header {
        head.push_str("Upgrade: websocket\r\n");
    }
    if answer.has_connection_header {
        head.push_str("Connection: keep-alive, Upgrade\r\n");
    }
    head.push_str(&format!(
        "Sec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: {}\r\n",
        answer.protocol
    ));
    head.push_str(answer.extra);
    for filler in 0..answer.filler {
        head.push_str(&format!("X-Filler-{filler}: 1\r\n"));
    }
    head.push_str("\r\n");
    head
}

/// A loopback listener that counts the TCP connections it accepts and
/// answers each with its [`Answer`].
struct Listener {
    url: String,
    accepted: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// The accept loop, kept so its handle is not discarded. It runs until
    /// the test process exits.
    _accept_loop: std::thread::JoinHandle<()>,
}

impl Listener {
    fn spawn(answer: Answer) -> Result<Self, Box<dyn std::error::Error>> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let accepted = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counter = std::sync::Arc::clone(&accepted);
        let accept_loop = std::thread::spawn(move || {
            let mut held = Vec::with_capacity(MAX_HELD);
            for stream in listener.incoming().flatten() {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                answer(stream, &mut held);
            }
        });
        Ok(Self {
            url,
            accepted,
            _accept_loop: accept_loop,
        })
    }

    fn accepted(&self) -> u64 {
        // Let a connection still in the accept queue be counted.
        std::thread::sleep(std::time::Duration::from_millis(200));
        self.accepted.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Answer one request: a relay WebSocket upgrade with [`upgrade_answer`]
/// when `upgrade` shapes one, anything else with [`PING_OK`].
fn respond(mut stream: std::net::TcpStream, upgrade: Option<UpgradeAnswer>) {
    let Some(request) = request_head(&mut stream) else {
        return;
    };
    let request = String::from_utf8_lossy(&request);
    let is_upgrade = request.to_ascii_lowercase().contains("upgrade: websocket");
    let response = match upgrade {
        Some(answer) if is_upgrade => upgrade_answer(&request, answer),
        Some(_) | None => PING_OK.to_owned(),
    };
    if stream.write_all(response.as_bytes()).is_err() {
        // The client hung up; it has its answer or does not want it.
    }
}

/// The request head, or `None` when the client sends none in two seconds.
fn request_head(stream: &mut std::net::TcpStream) -> Option<Vec<u8>> {
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .ok()?;
    let mut request = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 512];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(read) => request.extend_from_slice(chunk.get(..read).unwrap_or_default()),
        }
    }
    Some(request)
}

/// Most files [`file_listing`] lists; a vault fixture holds a few dozen.
const MAX_LISTED_FILES: usize = 4096;

/// Every file below `root`, relative, with its length.
fn file_listing(
    root: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, u64>, Box<dyn std::error::Error>> {
    assert!(root.is_dir(), "a listing starts at a directory");
    let mut files = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else {
                if files.len() >= MAX_LISTED_FILES {
                    return Err(format!("more than {MAX_LISTED_FILES} files to list").into());
                }
                let relative = path.strip_prefix(root)?.to_string_lossy().into_owned();
                files.insert(relative, entry.metadata()?.len());
            }
        }
    }
    assert!(
        files.keys().all(|name| !name.starts_with('/')),
        "listed names are relative to the root"
    );
    Ok(files)
}

#[test]
fn doctor_reports_pinned_head_and_scope_metadata_without_note_plaintext() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_secret_workspace(&root)?;
    let node = node_id(&root)?;
    let root_str = path_str(&root)?;
    let args = [
        "sync",
        "doctor",
        root_str,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--json",
    ];
    let output = mneme(&args)?;
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "doctor failed: {stderr}");
    assert_no_plaintext(&stdout);
    assert_no_plaintext(&stderr);
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    let status = succeed(&["sync", "status", root_str])?;
    assert_eq!(report["schema"], "mneme.sync.doctor.v3");
    assert_eq!(report["identity"]["ready"], true);
    assert_eq!(report["identity"]["nodeId"], node);
    assert_eq!(report["probeIdentity"], "ephemeral-diagnostic");
    assert_eq!(report["discovery"], "offline");
    assert_eq!(report["relay"]["mode"], "disabled");
    assert_eq!(report["relay"]["relayPolicy"], "public_forbidden");
    // No endpoint was bound and no relay probed: the doctor used no network.
    assert_eq!(report["relay"]["observedPublicRelayContact"], "none");
    assert_eq!(report["path"]["status"], "offline_local_only");
    assert_eq!(report["workspace"]["revision"], status["revision"]);
    assert_eq!(
        report["workspace"]["headRevisionDigest"],
        status["headRevisionDigest"]
    );
    assert_eq!(report["workspace"]["sequence"], status["sequence"]);
    assert!(report["workspace"]["eligibilityGeneration"].is_u64());
    assert_eq!(report["sync"]["vaultId"], status["vaultId"]);
    assert_eq!(report["sync"]["remoteHeadStatus"], "unknown");
    let scope = &report["sync"]["scope"];
    assert_eq!(scope["scope"], "project:cedar");
    assert_eq!(scope["source"], "metadata_only");
    assert_eq!(scope["encryptedAtRest"], false);
    assert_eq!(scope["receiptCount"], 0);
    assert_eq!(scope["recordFingerprint"], serde_json::Value::Null);

    let plain = mneme(&args[..args.len() - 1])?;
    assert!(plain.status.success(), "text doctor failed");
    let plain_text = text(&plain.stdout);
    assert_no_plaintext(&plain_text);
    assert!(plain_text.contains("path.status: offline_local_only"));
    Ok(())
}

#[test]
fn doctor_scope_never_reads_record_payloads() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_secret_workspace(&root)?;
    let blobs = file_listing(&root.join("blobs"))?;
    assert!(!blobs.is_empty(), "the import stored no blob");
    for (relative, length) in &blobs {
        let path = root.join("blobs").join(relative);
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        let garbage = vec![b'Z'; usize::try_from(*length)?];
        std::fs::write(&path, garbage)?;
    }
    let args = [
        "sync",
        "doctor",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--json",
    ];
    let output = mneme(&args)?;
    let stdout = text(&output.stdout);
    assert!(
        output.status.success(),
        "doctor read a corrupted payload: {}",
        text(&output.stderr)
    );
    assert_no_plaintext(&stdout);
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(report["sync"]["scope"]["source"], "metadata_only");
    Ok(())
}

#[test]
fn doctor_creates_no_identity_and_writes_no_file() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let before = file_listing(&root)?;
    let peer = node_id(&dir.path().join("peer-state"))?;
    let peer_addr = silent_udp_addr()?;
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--discovery",
        "offline",
        "--peer",
        &peer,
        "--peer-addr",
        &peer_addr,
        "--probe-timeout-ms",
        "500",
        "--json",
    ])?;
    let after = file_listing(&root)?;
    assert_eq!(before, after);
    assert!(!root.join("sync/identity.key").exists());
    assert_eq!(report["identity"]["ready"], false);
    assert_eq!(report["path"]["probeIdentity"], "ephemeral-diagnostic");
    Ok(())
}

#[test]
fn private_only_unusable_relay_disables_relays_and_leaves_contact_unknown() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let peer = node_id(&dir.path().join("peer-state"))?;
    let relay = format!("http://127.0.0.1:{}", closed_port()?);
    let peer_addr = silent_udp_addr()?;
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--relay-mode",
        "private-only",
        "--relay-url",
        &relay,
        "--peer",
        &peer,
        "--peer-addr",
        &peer_addr,
        "--peer-relay",
        &relay,
        "--probe-timeout-ms",
        "1000",
        "--json",
    ])?;
    assert_eq!(report["discovery"], "offline");
    assert_eq!(report["relay"]["mode"], "private-only");
    assert_eq!(report["relay"]["relayPolicy"], "public_forbidden");
    let probe = &report["relay"]["relayUrls"][0];
    assert_eq!(probe["status"], "unusable");
    assert_eq!(probe["selected"], false);
    assert_eq!(probe["tcpOk"], false);
    assert_eq!(probe["httpPingOk"], false);
    assert_eq!(probe["relayTransportVerified"], false);
    assert_eq!(probe["tcpConnect"]["status"], "unreachable");
    assert_eq!(probe["httpPing"]["probe"], "http_ping");
    assert_eq!(probe["relayTransport"]["probe"], "websocket_upgrade");
    assert_eq!(report["relay"]["selection"], "fail_closed_blocked");
    // The failed relay is not installed: relays are disabled outright.
    assert_eq!(report["relay"]["selectedRelays"], serde_json::json!([]));
    // A probe endpoint ran and its handshake failed, so silence proves
    // nothing about relay contact.
    assert_eq!(report["relay"]["observedPublicRelayContact"], "unknown");
    assert_eq!(report["path"]["status"], "unreachable");
    assert_eq!(report["path"]["peer"], peer);
    assert_eq!(report["path"]["route"]["source"], "explicit");
    // The failed relay is left out of the peer route too.
    assert_eq!(report["path"]["route"]["relayUrls"], serde_json::json!([]));
    Ok(())
}

#[test]
fn only_a_relay_whose_transport_answers_is_selected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let bare = Listener::spawn(answer_hang_up)?;
    let ping_only = Listener::spawn(answer_ping_only)?;
    let relay = Listener::spawn(answer_relay)?;
    let closed = format!("http://127.0.0.1:{}", closed_port()?);
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--relay-mode",
        "private-only",
        "--relay-url",
        &closed,
        "--relay-url",
        &bare.url,
        "--relay-url",
        &ping_only.url,
        "--relay-url",
        &relay.url,
        "--probe-timeout-ms",
        "1500",
        "--json",
    ])?;
    let probes = &report["relay"]["relayUrls"];
    assert_eq!(probes[0]["status"], "unusable");
    assert_eq!(probes[1]["tcpOk"], true);
    assert_eq!(probes[1]["httpPingOk"], false);
    assert_eq!(probes[1]["status"], "unusable");
    // A healthy `/ping` in front of a broken relay upstream is HTTP health
    // only, never verified relay transport.
    assert_eq!(probes[2]["httpPingOk"], true);
    assert_eq!(probes[2]["relayTransportVerified"], false);
    assert_eq!(probes[2]["status"], "unusable");
    assert_eq!(probes[2]["selected"], false);
    assert_eq!(probes[3]["httpPingOk"], true);
    assert_eq!(probes[3]["relayTransportVerified"], true);
    assert!(probes[3]["relayTransport"]["rttMicros"].is_u64());
    assert_eq!(probes[3]["status"], "usable");
    assert_eq!(probes[3]["selected"], true);
    assert_eq!(report["relay"]["selection"], "private");
    assert_eq!(
        trimmed(&report["relay"]["selectedRelays"][0]),
        Some(relay.url.as_str())
    );
    assert_eq!(
        report["relay"]["selectedRelays"][1],
        serde_json::Value::Null
    );
    assert_eq!(report["path"]["status"], "not_probed");
    Ok(())
}

#[test]
fn the_handshake_values_match_the_rfc_6455_example() {
    // RFC 6455 §1.3 and §4.1: the sample nonce, its key, and its accept.
    assert_eq!(
        websocket::encode_key(*b"the sample nonce"),
        "dGhlIHNhbXBsZSBub25jZQ=="
    );
    assert_eq!(
        websocket::accept_for("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

/// The doctor's report on a relay answering the upgrade with `first`,
/// listed before a sound relay, and the sound relay's URL.
fn probe_before_sound(
    first: Answer,
) -> Result<(serde_json::Value, String), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let first = Listener::spawn(first)?;
    let sound = Listener::spawn(answer_relay)?;
    assert_ne!(
        first.url, sound.url,
        "the two relays listen on distinct ports"
    );
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--relay-mode",
        "private-only",
        "--relay-url",
        &first.url,
        "--relay-url",
        &sound.url,
        "--probe-timeout-ms",
        "1500",
        "--json",
    ])?;
    assert!(
        report["relay"]["relayUrls"].is_array(),
        "the report lists the probed relays"
    );
    Ok((report, sound.url.clone()))
}

/// List a relay answering the upgrade with `flawed`, then a sound relay,
/// and require the flawed one to fail transport verification for a reason
/// naming `defect` and the selection to fail over to the sound one.
fn assert_fails_over(flawed: Answer, defect: &str) -> TestResult {
    let (report, sound_url) = probe_before_sound(flawed)?;
    let probes = &report["relay"]["relayUrls"];
    assert_eq!(probes[0]["httpPingOk"], true);
    assert_eq!(probes[0]["relayTransportVerified"], false);
    let reason = probes[0]["relayTransport"]["reason"]
        .as_str()
        .unwrap_or_default();
    assert!(reason.contains(defect), "{reason}");
    assert_eq!(probes[0]["selected"], false);
    assert_eq!(probes[1]["relayTransportVerified"], true);
    assert_eq!(probes[1]["selected"], true);
    assert_eq!(
        trimmed(&report["relay"]["selectedRelays"][0]),
        Some(sound_url.as_str())
    );
    assert_eq!(
        report["relay"]["selectedRelays"][1],
        serde_json::Value::Null
    );
    Ok(())
}

#[test]
fn an_unoffered_relay_protocol_version_fails_over() -> TestResult {
    assert_fails_over(answer_unsupported_version, "iroh-relay protocol")
}

#[test]
fn an_accept_for_another_key_fails_over() -> TestResult {
    assert_fails_over(answer_wrong_accept, "Sec-WebSocket-Accept")
}

#[test]
fn an_upgrade_answer_without_upgrade_header_fails_over() -> TestResult {
    assert_fails_over(answer_without_upgrade, "Upgrade: websocket")
}

#[test]
fn an_upgrade_answer_without_connection_header_fails_over() -> TestResult {
    assert_fails_over(answer_without_connection, "Connection: upgrade")
}

#[test]
fn a_repeated_relay_protocol_fails_over() -> TestResult {
    assert_fails_over(answer_repeated_protocol, "repeats Sec-WebSocket-Protocol")
}

#[test]
fn a_repeated_accept_fails_over() -> TestResult {
    assert_fails_over(answer_repeated_accept, "repeats Sec-WebSocket-Accept")
}

#[test]
fn an_unoffered_extension_fails_over() -> TestResult {
    assert_fails_over(answer_unoffered_extension, "Sec-WebSocket-Extensions")
}

#[test]
fn an_answer_past_the_relay_client_header_limit_fails_over() -> TestResult {
    assert_fails_over(answer_past_header_limit, "26 headers")
}

#[test]
fn duplicate_relay_urls_are_deduplicated_in_probes_and_selected_relays() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let root_str = path_str(&root)?;
    let first = Listener::spawn(answer_relay)?;
    let second = Listener::spawn(answer_relay)?;
    let first_with_slash = format!("{}/", first.url);
    let private_only = succeed(&[
        "sync",
        "doctor",
        root_str,
        "--relay-mode",
        "private-only",
        "--relay-url",
        &first.url,
        "--relay-url",
        &first.url,
        "--relay-url",
        &first_with_slash,
        "--relay-url",
        &second.url,
        "--relay-url",
        &second.url,
        "--probe-timeout-ms",
        "1500",
        "--json",
    ])?;
    let probes = private_only["relay"]["relayUrls"]
        .as_array()
        .ok_or("relayUrls is a list")?;
    assert_eq!(probes.len(), 2);
    assert_eq!(trimmed(&probes[0]["url"]), Some(first.url.as_str()));
    assert_eq!(probes[0]["selected"], true);
    assert_eq!(trimmed(&probes[1]["url"]), Some(second.url.as_str()));
    assert_eq!(probes[1]["selected"], true);
    let selected = private_only["relay"]["selectedRelays"]
        .as_array()
        .ok_or("selectedRelays is a list")?;
    assert_eq!(selected.len(), 2);
    assert_eq!(trimmed(&selected[0]), Some(first.url.as_str()));
    assert_eq!(trimmed(&selected[1]), Some(second.url.as_str()));

    let private_preferred = succeed(&[
        "sync",
        "doctor",
        root_str,
        "--relay-mode",
        "private-preferred",
        "--relay-url",
        &first.url,
        "--relay-url",
        &first.url,
        "--relay-url",
        &second.url,
        "--probe-timeout-ms",
        "1500",
        "--json",
    ])?;
    let preferred_probes = private_preferred["relay"]["relayUrls"]
        .as_array()
        .ok_or("relayUrls is a list")?;
    assert_eq!(preferred_probes.len(), 2);
    assert_eq!(
        trimmed(&preferred_probes[0]["url"]),
        Some(first.url.as_str())
    );
    assert_eq!(preferred_probes[0]["selected"], true);
    assert_eq!(
        trimmed(&preferred_probes[1]["url"]),
        Some(second.url.as_str())
    );
    assert_eq!(preferred_probes[1]["selected"], false);
    let preferred_selected = private_preferred["relay"]["selectedRelays"]
        .as_array()
        .ok_or("selectedRelays is a list")?;
    assert_eq!(preferred_selected.len(), 1);
    assert_eq!(trimmed(&preferred_selected[0]), Some(first.url.as_str()));
    Ok(())
}

#[test]
fn an_answer_at_the_relay_client_header_limit_is_selected() -> TestResult {
    let (report, sound_url) = probe_before_sound(answer_at_header_limit)?;
    let probes = &report["relay"]["relayUrls"];
    assert_eq!(probes[0]["relayTransportVerified"], true);
    assert_eq!(probes[0]["selected"], true);
    // Private-only hands the engine every relay that passed, in one
    // allowlist, so both are given to the endpoint, in listed order.
    assert_eq!(probes[1]["selected"], true);
    let selected = report["relay"]["selectedRelays"]
        .as_array()
        .ok_or("selectedRelays is a list")?;
    assert_eq!(selected.len(), 2);
    assert_eq!(trimmed(&selected[1]), Some(sound_url.as_str()));
    Ok(())
}

#[test]
fn a_stalled_http_answer_keeps_the_tcp_result() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let stalled = Listener::spawn(answer_stall)?;
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--relay-mode",
        "private-only",
        "--relay-url",
        &stalled.url,
        "--probe-timeout-ms",
        "800",
        "--json",
    ])?;
    let probe = &report["relay"]["relayUrls"][0];
    assert_eq!(probe["tcpOk"], true);
    assert_eq!(probe["httpPingOk"], false);
    assert_eq!(probe["relayTransportVerified"], false);
    let reason = probe["httpPing"]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains("timed out"), "{reason}");
    assert_eq!(report["relay"]["selection"], "fail_closed_blocked");
    Ok(())
}

#[test]
fn a_peer_relay_must_match_a_listed_relay_path_and_is_sent_as_listed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let root_str = path_str(&root)?;
    let peer = node_id(&dir.path().join("peer-state"))?;
    let relay = Listener::spawn(answer_relay)?;
    let port = relay.url.rsplit(':').next().ok_or("listener port")?;
    let listed = format!("http://localhost:{port}/private");
    let doctor = |peer_relay: &str| {
        mneme(&[
            "sync",
            "doctor",
            root_str,
            "--relay-mode",
            "private-only",
            "--relay-url",
            &listed,
            "--peer",
            &peer,
            "--peer-relay",
            peer_relay,
            "--probe-timeout-ms",
            "1000",
            "--json",
        ])
    };
    for other in ["other", "private/sub", "privatex", ""] {
        let output = doctor(&format!("http://localhost:{port}/{other}"))?;
        assert!(!output.status.success(), "/{other} was accepted");
        let stderr = text(&output.stderr);
        assert!(stderr.contains("path must match"), "/{other}: {stderr}");
    }
    assert_eq!(relay.accepted(), 0, "a refused prefix reached the network");
    // Another spelling of the listed relay is forwarded as the listed URL.
    let output = doctor(&format!("http://LOCALHOST.:{port}/private/"))?;
    assert!(output.status.success(), "{}", text(&output.stderr));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(report["relay"]["selection"], "private");
    assert_eq!(
        report["path"]["route"]["relayUrls"],
        serde_json::json!([format!("http://localhost:{port}/private/")])
    );
    Ok(())
}

#[test]
fn an_identity_key_padded_past_its_size_limit_is_refused() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    node_id(&root)?;
    let key_path = root.join("sync/identity.key");
    let key = std::fs::read_to_string(&key_path)?;
    let padded = format!("{}{}", key.trim(), " ".repeat(300));
    std::fs::write(&key_path, padded)?;
    let stderr = refuse(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--discovery",
        "offline",
        "--json",
    ])?;
    assert!(stderr.contains("larger than 256 bytes"), "{stderr}");
    assert!(!stderr.contains(key.trim()), "the key was echoed");
    Ok(())
}

#[test]
fn private_preferred_reports_its_public_fallback() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let relay = format!("https://127.0.0.1:{}", closed_port()?);
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--relay-mode",
        "private-preferred",
        "--relay-url",
        &relay,
        "--probe-timeout-ms",
        "500",
        "--json",
    ])?;
    assert_eq!(report["relay"]["selection"], "public_fallback");
    assert_eq!(report["relay"]["selectedRelays"], serde_json::json!([]));
    assert_eq!(report["relay"]["relayPolicy"], "public_permitted");
    // No endpoint was bound, but the listed relay was probed, and a listed
    // address may itself be a public relay: the contact is not `none`.
    assert_eq!(report["relay"]["observedPublicRelayContact"], "unknown");
    Ok(())
}

#[test]
fn relay_options_are_validated_before_any_network_use() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let root_str = path_str(&root)?;
    let doctor = |extra: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
        let mut args = vec!["sync", "doctor", root_str];
        args.extend_from_slice(extra);
        refuse(&args)
    };
    let missing = doctor(&["--relay-mode", "private-only"])?;
    assert!(
        missing.contains("needs at least one --relay-url"),
        "{missing}"
    );
    let public_url = doctor(&[
        "--relay-mode",
        "default-public",
        "--relay-url",
        "https://relay.example",
    ])?;
    assert!(public_url.contains("takes no --relay-url"), "{public_url}");
    let n0 = doctor(&[
        "--relay-mode",
        "private-only",
        "--relay-url",
        "https://euc1-1.relay.n0.iroh.link./",
    ])?;
    assert!(n0.contains("public n0 relay"), "{n0}");
    let scheme = doctor(&[
        "--relay-mode",
        "private-only",
        "--relay-url",
        "ftp://relay.example",
    ])?;
    assert!(
        scheme.contains("--relay-url #1 rejected: scheme"),
        "{scheme}"
    );
    let orphan = doctor(&["--relay-url", "https://relay.example"])?;
    assert!(orphan.contains("--relay-mode"), "{orphan}");
    let many: Vec<String> = (0..9)
        .map(|index| format!("https://relay{index}.example"))
        .collect();
    let mut too_many = vec!["--relay-mode", "private-only"];
    for url in &many {
        too_many.extend(["--relay-url", url.as_str()]);
    }
    let fan_out = doctor(&too_many)?;
    assert!(fan_out.contains("at most 8 --relay-url"), "{fan_out}");
    let conflict = refuse(&[
        "sync",
        "serve",
        root_str,
        "--scope",
        "project:cedar",
        "--no-relay",
        "--relay-mode",
        "private-only",
        "--relay-url",
        "https://relay.example",
    ])?;
    assert!(conflict.contains("cannot be used with"), "{conflict}");
    Ok(())
}

#[test]
fn rejected_relay_urls_never_echo_credentials_or_tokens() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let root_str = path_str(&root)?;
    for (url, component) in [
        (
            "https://operator:hunter2-SECRETPW@relay.example",
            "credentials",
        ),
        ("https://relay.example/?token=SECRETTOKEN-91", "query"),
        ("https://relay.example/#SECRETFRAG-17", "fragment"),
    ] {
        let stderr = refuse(&[
            "sync",
            "doctor",
            root_str,
            "--relay-mode",
            "private-only",
            "--relay-url",
            "https://relay.example",
            "--relay-url",
            url,
        ])?;
        assert!(
            stderr.contains(&format!("--relay-url #2 rejected: {component}")),
            "{stderr}"
        );
        assert!(!stderr.contains("SECRET"), "{stderr}");
        assert!(!stderr.contains("relay.example"), "{stderr}");
    }
    Ok(())
}

#[test]
fn private_only_refuses_ambient_discovery() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let peer = node_id(&dir.path().join("peer-state"))?;
    let root_str = path_str(&root)?;
    for discovery in ["mdns", "mdns-dht"] {
        for command in [
            vec!["sync", "doctor", root_str],
            vec!["sync", "serve", root_str, "--scope", "project:cedar"],
            vec![
                "sync",
                "pull",
                root_str,
                "--peer",
                &peer,
                "--scope",
                "project:cedar",
            ],
        ] {
            let mut args = command;
            args.extend([
                "--relay-mode",
                "private-only",
                "--relay-url",
                "http://127.0.0.1:9",
                "--discovery",
                discovery,
            ]);
            let stderr = refuse(&args)?;
            assert!(
                stderr.contains(&format!(
                    "--relay-mode private-only refuses --discovery {discovery}"
                )),
                "{args:?}: {stderr}"
            );
        }
    }
    Ok(())
}

/// Two peers allowed to sync `project:cedar` with each other: a source with
/// a committed note and an empty destination.
struct PeerPair {
    dir: tempfile::TempDir,
    source: std::path::PathBuf,
    dest: std::path::PathBuf,
    source_id: String,
}

impl PeerPair {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("source");
        let dest = dir.path().join("dest");
        init_secret_workspace(&source)?;
        let source_id = node_id(&source)?;
        let dest_id = node_id(&dest)?;
        assert_eq!(source_id.len(), 64, "a node id is 64 hex digits");
        assert_ne!(source_id, dest_id, "the peers need distinct identities");
        allow_peer(
            &source,
            PeerGrant {
                peer: &dest_id,
                label: "dest",
            },
        )?;
        allow_peer(
            &dest,
            PeerGrant {
                peer: &source_id,
                label: "source",
            },
        )?;
        Ok(Self {
            dir,
            source,
            dest,
            source_id,
        })
    }
}

/// A peer a device lets sync `project:cedar`, and the label it records.
struct PeerGrant<'a> {
    peer: &'a str,
    label: &'a str,
}

/// Let the device at `root` sync `project:cedar` with `grant.peer`.
fn allow_peer(root: &std::path::Path, grant: PeerGrant<'_>) -> TestResult {
    succeed(&[
        "sync",
        "peer",
        "allow",
        path_str(root)?,
        "--peer",
        grant.peer,
        "--label",
        grant.label,
        "--scope",
        "project:cedar",
    ])?;
    Ok(())
}

fn stop(child: &mut std::process::Child) {
    if child.kill().is_err() {
        // The server may already have exited at its --max-seconds bound.
    }
    if child.wait().is_err() {
        // Already reaped; cleanup is best-effort.
    }
}

fn wait_ready(path: &std::path::Path) -> Option<serde_json::Value> {
    for _ in 0..200 {
        if let Ok(bytes) = std::fs::read(path)
            && let Ok(ready) = serde_json::from_slice(&bytes)
        {
            return Some(ready);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

fn spawn_serve(
    source: &std::path::Path,
    ready_file: &std::path::Path,
    extra: &[&str],
) -> Result<std::process::Child, Box<dyn std::error::Error>> {
    assert!(source.is_dir(), "serve needs an initialised source");
    assert!(
        !ready_file.exists(),
        "a stale ready file would be read first"
    );
    let mut args = vec![
        "sync",
        "serve",
        path_str(source)?,
        "--scope",
        "project:cedar",
        "--max-seconds",
        "30",
        "--ready-file",
        path_str(ready_file)?,
    ];
    args.extend_from_slice(extra);
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .current_dir(repository())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?)
}

/// Where a private-only pull goes: the destination vault, the served
/// peer's id and direct address, the listed private relay, and the peer
/// relay the route names.
#[derive(Clone, Copy)]
struct PullRoute<'a> {
    dest: &'a str,
    peer: &'a str,
    addr: &'a str,
    private: &'a str,
    peer_relay: &'a str,
}

/// A private-only pull along `route`.
fn private_only_pull(route: PullRoute<'_>) -> Vec<&str> {
    vec![
        "sync",
        "pull",
        route.dest,
        "--peer",
        route.peer,
        "--scope",
        "project:cedar",
        "--peer-addr",
        route.addr,
        "--relay-mode",
        "private-only",
        "--relay-url",
        route.private,
        "--peer-relay",
        route.peer_relay,
    ]
}

/// The three listening relays of the private-only pull test: the listed
/// private relay, an unlisted one standing in for a public relay, and the
/// control the private-preferred pull may dial.
#[derive(Clone, Copy)]
struct TestRelays<'a> {
    private: &'a str,
    public: &'a str,
    control: &'a str,
}

/// The pull, refused and permitted, against a private-only server, then a
/// control: private-preferred does not restrict `--peer-relay`, and Iroh
/// dials the peer relay it names. Returns the refused pull's stderr and the
/// permitted pull's report.
fn private_only_pulls(
    pair: &PeerPair,
    ready_file: &std::path::Path,
    relays: TestRelays<'_>,
) -> Result<(String, serde_json::Value), Box<dyn std::error::Error>> {
    assert_ne!(
        relays.private, relays.public,
        "the unlisted relay is distinct"
    );
    assert_ne!(
        relays.private, relays.control,
        "the control relay is distinct"
    );
    let ready = wait_ready(ready_file).ok_or("serve never became ready")?;
    let route = PullRoute {
        dest: path_str(&pair.dest)?,
        peer: &pair.source_id,
        addr: ready["addrs"][0].as_str().ok_or("ready addr")?,
        private: relays.private,
        peer_relay: relays.public,
    };
    let refused = refuse(&private_only_pull(route))?;
    let permitted = succeed(&private_only_pull(PullRoute {
        peer_relay: relays.private,
        ..route
    }))?;
    let mut preferred = private_only_pull(PullRoute {
        peer_relay: relays.control,
        ..route
    });
    if let Some(mode) = preferred.iter_mut().find(|arg| **arg == "private-only") {
        *mode = "private-preferred";
    }
    succeed(&preferred)?;
    Ok((refused, permitted))
}

#[test]
fn private_only_serve_and_pull_never_contact_an_unlisted_relay() -> TestResult {
    let pair = PeerPair::new()?;
    let private = Listener::spawn(answer_relay)?;
    let public = Listener::spawn(answer_relay)?;
    let control = Listener::spawn(answer_relay)?;
    let ready_file = pair.dir.path().join("ready.json");
    let mut serve = spawn_serve(
        &pair.source,
        &ready_file,
        &["--relay-mode", "private-only", "--relay-url", &private.url],
    )?;
    let relays = TestRelays {
        private: &private.url,
        public: &public.url,
        control: &control.url,
    };
    let pulled = private_only_pulls(&pair, &ready_file, relays);
    stop(&mut serve);
    let (refused, permitted) = pulled?;
    assert!(
        refused.contains("--peer-relay #1 is not one of the --relay-url private relays"),
        "{refused}"
    );
    assert!(!refused.contains(&public.url), "{refused}");
    assert_eq!(permitted["verifyHealthy"], true);
    assert_eq!(permitted["scope"], "project:cedar");
    assert_eq!(public.accepted(), 0);
    // The listener would have seen a dial: the control pull's peer relay did.
    assert!(
        control.accepted() > 0,
        "the control pull never dialed its peer relay"
    );
    Ok(())
}

#[test]
fn private_only_bootstrap_is_refused_before_any_listed_relay_is_contacted() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let bootstrap = node_id(&dir.path().join("peer-state"))?;
    let first = Listener::spawn(answer_relay)?;
    let second = Listener::spawn(answer_relay)?;
    let stderr = refuse(&[
        "sync",
        "serve",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        &first.url,
        "--relay-url",
        &second.url,
        "--bootstrap",
        &bootstrap,
    ])?;
    assert!(stderr.contains("drop --bootstrap"), "{stderr}");
    assert_eq!(first.accepted(), 0);
    assert_eq!(second.accepted(), 0);
    Ok(())
}

/// The two numeric bounds an admission policy records.
#[derive(Clone, Copy)]
struct PolicyBounds {
    max_peers: u64,
    rate_kib_per_sec: u64,
}

impl PolicyBounds {
    /// Four peers per endpoint at 512 KiB/s.
    const TYPICAL: Self = Self {
        max_peers: 4,
        rate_kib_per_sec: 512,
    };
}

struct AdmissionFixture {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    policy: std::path::PathBuf,
    device: String,
    enrolled: String,
    banned: String,
    stranger: String,
}

impl AdmissionFixture {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("vault");
        init_workspace(&root)?;
        let device = node_id(&root)?;
        let enrolled = node_id(&dir.path().join("enrolled"))?;
        let banned = node_id(&dir.path().join("banned"))?;
        let stranger = node_id(&dir.path().join("stranger"))?;
        let policy = dir.path().join("admission.json");
        Ok(Self {
            _dir: dir,
            root,
            policy,
            device,
            enrolled,
            banned,
            stranger,
        })
    }

    fn write_policy(&self, bounds: PolicyBounds) -> TestResult {
        let policy = serde_json::json!({
            "enrolledEndpoints": [self.enrolled, self.banned, self.device],
            "bannedEndpoints": [self.banned],
            "maxPeersPerEndpoint": bounds.max_peers,
            "rateLimitKibPerSec": bounds.rate_kib_per_sec,
        });
        std::fs::write(&self.policy, serde_json::to_vec(&policy)?)?;
        Ok(())
    }

    fn args<'a>(&'a self, peer: &'a str) -> Result<Vec<&'a str>, Box<dyn std::error::Error>> {
        Ok(vec![
            "sync",
            "doctor",
            path_str(&self.root)?,
            "--discovery",
            "offline",
            "--peer",
            peer,
            "--admission-policy",
            path_str(&self.policy)?,
            "--probe-timeout-ms",
            "300",
            "--json",
        ])
    }

    fn decision(&self, peer: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let report = succeed(&self.args(peer)?)?;
        Ok(report["path"]["admission"]["relayPolicy"]["decision"].clone())
    }
}

#[test]
fn key_admission_admits_enrolled_and_refuses_banned_or_unknown_endpoints() -> TestResult {
    let fixture = AdmissionFixture::new()?;
    fixture.write_policy(PolicyBounds::TYPICAL)?;
    assert_eq!(fixture.decision(&fixture.enrolled)?, "admitted");
    assert_eq!(fixture.decision(&fixture.banned)?, "banned");
    assert_eq!(fixture.decision(&fixture.stranger)?, "not_enrolled");
    let report = succeed(&fixture.args(&fixture.enrolled)?)?;
    let policy = &report["path"]["admission"]["relayPolicy"];
    assert_eq!(policy["enrolledCount"], 3);
    assert_eq!(policy["bannedCount"], 1);
    assert_eq!(policy["rateLimitKibPerSec"], 512);
    assert_eq!(report["path"]["admission"]["localAllowlist"], "not_allowed");
    assert_eq!(report["identity"]["relayAdmission"], "admitted");
    assert_eq!(report["path"]["probeIdentity"], "ephemeral-diagnostic");
    // A probe endpoint was bound, so contact cannot be ruled out.
    assert_eq!(report["relay"]["observedPublicRelayContact"], "unknown");
    Ok(())
}

#[test]
fn key_admission_bounds_are_enforced() -> TestResult {
    let fixture = AdmissionFixture::new()?;
    for (max_peers, rate, message) in [
        (4, 0, "rateLimitKibPerSec"),
        (4, 4_194_304, "rateLimitKibPerSec"),
        (0, 512, "maxPeersPerEndpoint"),
        (65, 512, "maxPeersPerEndpoint"),
    ] {
        fixture.write_policy(PolicyBounds {
            max_peers,
            rate_kib_per_sec: rate,
        })?;
        let stderr = refuse(&fixture.args(&fixture.enrolled)?)?;
        assert!(stderr.contains(message), "{max_peers}/{rate}: {stderr}");
    }
    fixture.write_policy(PolicyBounds {
        max_peers: 64,
        rate_kib_per_sec: 4_194_303,
    })?;
    assert_eq!(fixture.decision(&fixture.enrolled)?, "admitted");
    let empty = serde_json::json!({
        "enrolledEndpoints": [],
        "maxPeersPerEndpoint": 4,
        "rateLimitKibPerSec": 512,
    });
    std::fs::write(&fixture.policy, serde_json::to_vec(&empty)?)?;
    let stderr = refuse(&fixture.args(&fixture.enrolled)?)?;
    assert!(stderr.contains("enrolls no endpoint"), "{stderr}");
    Ok(())
}

#[test]
fn admission_policy_reads_are_bounded_and_never_echo_entries() -> TestResult {
    let fixture = AdmissionFixture::new()?;
    let malformed = serde_json::json!({
        "enrolledEndpoints": [fixture.enrolled, "SECRET-not-an-endpoint-id"],
        "maxPeersPerEndpoint": 4,
        "rateLimitKibPerSec": 512,
    });
    std::fs::write(&fixture.policy, serde_json::to_vec(&malformed)?)?;
    let stderr = refuse(&fixture.args(&fixture.enrolled)?)?;
    assert!(
        stderr.contains("enrolledEndpoints[1] is not an Ed25519 endpoint id"),
        "{stderr}"
    );
    assert!(!stderr.contains("SECRET"), "{stderr}");
    std::fs::write(&fixture.policy, vec![b' '; 256 * 1024 + 1])?;
    let oversized = refuse(&fixture.args(&fixture.enrolled)?)?;
    assert!(oversized.contains("262144-byte limit"), "{oversized}");
    fixture.write_policy(PolicyBounds::TYPICAL)?;
    let link = fixture.policy.with_extension("link.json");
    std::os::unix::fs::symlink(&fixture.policy, &link)?;
    let mut args = fixture.args(&fixture.enrolled)?;
    let linked = path_str(&link)?;
    if let Some(slot) = args.iter_mut().find(|arg| arg.ends_with("admission.json")) {
        *slot = linked;
    }
    let followed = refuse(&args)?;
    assert!(followed.contains("read admission policy"), "{followed}");
    Ok(())
}

#[test]
fn doctor_dials_a_serving_peer_directly_and_measures_rtt() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source");
    let dest = dir.path().join("dest");
    init_secret_workspace(&source)?;
    init_workspace(&dest)?;
    let ready_file = dir.path().join("ready.json");
    let dest_str = path_str(&dest)?;
    let mut serve = spawn_serve(&source, &ready_file, &["--discovery", "offline"])?;
    let dial = || -> Result<(String, std::process::Output), Box<dyn std::error::Error>> {
        let ready = wait_ready(&ready_file).ok_or("serve never became ready")?;
        let node = ready["nodeId"].as_str().ok_or("ready nodeId")?.to_owned();
        let addr = ready["addrs"][0].as_str().ok_or("ready addr")?.to_owned();
        let args = [
            "sync",
            "doctor",
            dest_str,
            "--discovery",
            "offline",
            "--peer",
            &node,
            "--peer-addr",
            &addr,
            "--probe-timeout-ms",
            "5000",
            "--json",
        ];
        let output = mneme(&args)?;
        Ok((node, output))
    };
    let dialed = dial();
    stop(&mut serve);
    let (node, output) = dialed?;
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_no_plaintext(&stdout);
    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(report["path"]["peer"], node);
    assert_eq!(report["path"]["status"], "direct");
    assert_eq!(report["path"]["route"]["source"], "explicit");
    assert_eq!(report["path"]["route"]["addrCount"], 1);
    assert!(report["path"]["rttMicros"].is_u64());
    assert_eq!(report["relay"]["relayPolicy"], "public_forbidden");
    assert_eq!(report["relay"]["observedPublicRelayContact"], "unknown");
    Ok(())
}

/// Write a secret key file with restrictive `0o600` permissions on Unix.
fn write_secret_key_file(path: &std::path::Path, bytes: &[u8]) -> TestResult {
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

const TEST_KEY_TAG_PREFIX_HEX_LEN: usize = 16;
const TEST_SECRET_KEY_BYTES: usize = 32;

fn spawn_rendezvous(
    ready_file: &std::path::Path,
    extra: &[&str],
) -> Result<std::process::Child, Box<dyn std::error::Error>> {
    assert!(
        !ready_file.exists(),
        "a stale rendezvous ready file would be read first"
    );
    let mut args = vec![
        "sync",
        "rendezvous",
        "--bind",
        "127.0.0.1:0",
        "--max-seconds",
        "30",
        "--ready-file",
        path_str(ready_file)?,
    ];
    args.extend_from_slice(extra);
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .current_dir(repository())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?)
}

#[test]
fn blinded_dht_doctor_reports_fail_closed_plan_without_leaking_key_or_mutating_vault() -> TestResult
{
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_secret_workspace(&root)?;
    let before = file_listing(&root)?;
    let root_str = path_str(&root)?;

    let raw_key = [0x3c_u8; TEST_SECRET_KEY_BYTES];
    let hex_key = mneme_core::encode_hex_bytes(&raw_key);
    let hex_key_path = dir.path().join("namespace-hex.key");
    write_secret_key_file(&hex_key_path, format!("{hex_key}\n").as_bytes())?;
    let raw_key_path = dir.path().join("namespace-raw.key");
    write_secret_key_file(&raw_key_path, &raw_key)?;

    let args = [
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&hex_key_path)?,
        "--blinded-epoch-secs",
        "1800",
        "--blinded-ttl-secs",
        "600",
        "--json",
    ];
    let output = mneme(&args)?;
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "blinded doctor failed: {stderr}");
    assert_no_plaintext(&stdout);
    assert_no_plaintext(&stderr);
    assert!(!stdout.contains(&hex_key), "doctor leaked namespace key");
    assert!(!stderr.contains(&hex_key), "doctor leaked namespace key");
    assert_eq!(before, file_listing(&root)?);
    assert!(!root.join("sync/identity.key").exists());

    let report: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(report["discovery"], "blinded-dht");
    assert_eq!(report["discoveryPlan"]["mode"], "blinded-dht");
    assert_eq!(report["discoveryPlan"]["publicDhtAllowed"], false);
    assert_eq!(report["discoveryPlan"]["ambientMdnsAllowed"], false);
    assert_eq!(report["discoveryPlan"]["strictConfinement"], true);
    let blinded = &report["discoveryPlan"]["blindedDht"];
    assert_eq!(blinded["keyFileValid"], true);
    assert_eq!(blinded["epochSecs"], 1800);
    assert_eq!(blinded["announcementTtlSecs"], 600);
    let hex_tag = blinded["namespaceTagPrefix"]
        .as_str()
        .ok_or("namespaceTagPrefix")?;
    assert_eq!(hex_tag.len(), TEST_KEY_TAG_PREFIX_HEX_LEN);
    assert!(!hex_key.contains(hex_tag));
    assert_eq!(report["relay"]["mode"], "disabled");
    assert_eq!(report["relay"]["relayPolicy"], "public_forbidden");
    assert_eq!(report["relay"]["observedPublicRelayContact"], "none");

    // Raw 32-byte key file produces the exact same non-secret tag prefix.
    let raw_report = succeed(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&raw_key_path)?,
        "--json",
    ])?;
    assert_eq!(
        raw_report["discoveryPlan"]["blindedDht"]["namespaceTagPrefix"],
        hex_tag
    );

    let plain = mneme(&args[..args.len() - 1])?;
    assert!(plain.status.success(), "text blinded doctor failed");
    let plain_stdout = text(&plain.stdout);
    assert_no_plaintext(&plain_stdout);
    assert!(!plain_stdout.contains(&hex_key));
    assert!(plain_stdout.contains("discoveryPlan.publicDhtAllowed: false"));
    Ok(())
}

#[test]
fn blinded_dht_refuses_missing_all_zero_world_readable_and_invalid_configs() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let root_str = path_str(&root)?;

    let missing_flag = refuse(&["sync", "doctor", root_str, "--discovery", "blinded-dht"])?;
    assert!(
        missing_flag.contains("--namespace-key-file"),
        "{missing_flag}"
    );

    let absent_path = dir.path().join("does-not-exist.key");
    let absent = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&absent_path)?,
    ])?;
    assert!(absent.contains("read namespace key"), "{absent}");

    let zero_hex_path = dir.path().join("zero-hex.key");
    write_secret_key_file(
        &zero_hex_path,
        "0".repeat(TEST_SECRET_KEY_BYTES * 2).as_bytes(),
    )?;
    let zero_hex = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&zero_hex_path)?,
    ])?;
    assert!(zero_hex.contains("all zeros"), "{zero_hex}");

    let zero_raw_path = dir.path().join("zero-raw.key");
    write_secret_key_file(&zero_raw_path, &[0_u8; TEST_SECRET_KEY_BYTES])?;
    let zero_raw = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&zero_raw_path)?,
    ])?;
    assert!(zero_raw.contains("all zeros"), "{zero_raw}");

    let secret_hex = mneme_core::encode_hex_bytes(&[0x7d_u8; TEST_SECRET_KEY_BYTES]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let world_path = dir.path().join("world.key");
        std::fs::write(&world_path, secret_hex.as_bytes())?;
        std::fs::set_permissions(&world_path, std::fs::Permissions::from_mode(0o644))?;
        let world_err = refuse(&[
            "sync",
            "doctor",
            root_str,
            "--discovery",
            "blinded-dht",
            "--namespace-key-file",
            path_str(&world_path)?,
        ])?;
        assert!(world_err.contains("world-accessible"), "{world_err}");
        assert!(
            !world_err.contains(&secret_hex),
            "world-readable error echoed secret key"
        );
    }

    let valid_path = dir.path().join("valid.key");
    write_secret_key_file(&valid_path, secret_hex.as_bytes())?;
    let bad_epoch = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&valid_path)?,
        "--blinded-epoch-secs",
        "10",
    ])?;
    assert!(bad_epoch.contains("epoch_secs"), "{bad_epoch}");

    let mismatched = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "offline",
        "--namespace-key-file",
        path_str(&valid_path)?,
    ])?;
    assert!(
        mismatched.contains("--discovery blinded-dht"),
        "{mismatched}"
    );
    Ok(())
}

#[test]
fn private_rendezvous_doctor_validates_fail_closed_and_probes_live_server() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_secret_workspace(&root)?;
    let before = file_listing(&root)?;
    let root_str = path_str(&root)?;

    let topic_bytes = [0x5e_u8; TEST_SECRET_KEY_BYTES];
    let topic_hex = mneme_core::encode_hex_bytes(&topic_bytes);
    let topic_key_path = dir.path().join("topic.key");
    write_secret_key_file(&topic_key_path, format!("{topic_hex}\n").as_bytes())?;
    let topic_key_str = path_str(&topic_key_path)?;

    // Fail-closed validation checks before spawning any server.
    let missing_key = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "private-rendezvous",
    ])?;
    assert!(missing_key.contains("--topic-key-file"), "{missing_key}");

    let missing_peer = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        topic_key_str,
    ])?;
    assert!(missing_peer.contains("--rendezvous-peer"), "{missing_peer}");

    let dummy_peer = node_id(&dir.path().join("dummy-rv"))?;
    let missing_addr = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        topic_key_str,
        "--rendezvous-peer",
        &dummy_peer,
    ])?;
    assert!(
        missing_addr.contains("direct IP or relay address"),
        "{missing_addr}"
    );

    let zero_topic_path = dir.path().join("zero-topic.key");
    write_secret_key_file(&zero_topic_path, &[0_u8; TEST_SECRET_KEY_BYTES])?;
    let zero_topic = refuse(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        path_str(&zero_topic_path)?,
        "--rendezvous-peer",
        &dummy_peer,
        "--rendezvous-addr",
        "127.0.0.1:9",
    ])?;
    assert!(zero_topic.contains("all zeros"), "{zero_topic}");

    // Launch a real self-hosted rendezvous server and diagnose both static & live `--probe`.
    let rv_ready_file = dir.path().join("rv-ready.json");
    let mut rv_server = spawn_rendezvous(&rv_ready_file, &["--topic-key-file", topic_key_str])?;
    let run_checks = || -> TestResult {
        let rv_ready = wait_ready(&rv_ready_file).ok_or("rendezvous server never became ready")?;
        let rv_ready_raw = std::fs::read_to_string(&rv_ready_file)?;
        assert!(
            !rv_ready_raw.contains(&topic_hex),
            "rendezvous ready file leaked topic key"
        );
        assert_eq!(rv_ready["allowedTopicsCount"], 1);
        let rv_id = rv_ready["nodeId"].as_str().ok_or("rv nodeId")?;
        let rv_addr = rv_ready["addrs"][0].as_str().ok_or("rv addr")?;

        // Static plan diagnosis without `--probe` makes zero network contact.
        let static_output = mneme(&[
            "sync",
            "doctor",
            root_str,
            "--discovery",
            "private-rendezvous",
            "--topic-key-file",
            topic_key_str,
            "--rendezvous-peer",
            rv_id,
            "--rendezvous-addr",
            rv_addr,
            "--json",
        ])?;
        let static_stdout = text(&static_output.stdout);
        let static_stderr = text(&static_output.stderr);
        assert!(
            static_output.status.success(),
            "static rendezvous doctor failed: {static_stderr}"
        );
        assert_no_plaintext(&static_stdout);
        assert_no_plaintext(&static_stderr);
        assert!(!static_stdout.contains(&topic_hex));
        assert!(!static_stderr.contains(&topic_hex));
        assert_eq!(before, file_listing(&root)?);
        assert!(!root.join("sync/identity.key").exists());

        let static_report: serde_json::Value = serde_json::from_str(&static_stdout)?;
        assert_eq!(static_report["discovery"], "private-rendezvous");
        assert_eq!(static_report["discoveryPlan"]["publicDhtAllowed"], false);
        assert_eq!(static_report["discoveryPlan"]["ambientMdnsAllowed"], false);
        assert_eq!(static_report["discoveryPlan"]["strictConfinement"], true);
        let rv_plan = &static_report["discoveryPlan"]["privateRendezvous"];
        assert_eq!(rv_plan["keyFileValid"], true);
        assert_eq!(rv_plan["serverCount"], 1);
        assert_eq!(rv_plan["probeStatus"], "not_probed");
        assert_eq!(rv_plan["servers"][0]["peer"], rv_id);
        assert_eq!(rv_plan["servers"][0]["status"], "not_probed");
        assert_eq!(static_report["relay"]["relayPolicy"], "public_forbidden");
        assert_eq!(static_report["relay"]["observedPublicRelayContact"], "none");

        // Live `--probe` connects to the rendezvous server over `/mneme/rendezvous/1`.
        let probe_output = mneme(&[
            "sync",
            "doctor",
            root_str,
            "--discovery",
            "private-rendezvous",
            "--topic-key-file",
            topic_key_str,
            "--rendezvous-peer",
            rv_id,
            "--rendezvous-addr",
            rv_addr,
            "--probe",
            "--probe-timeout-ms",
            "5000",
            "--json",
        ])?;
        let probe_stdout = text(&probe_output.stdout);
        let probe_stderr = text(&probe_output.stderr);
        assert!(
            probe_output.status.success(),
            "live rendezvous probe failed: {probe_stderr}"
        );
        assert_no_plaintext(&probe_stdout);
        assert!(!probe_stdout.contains(&topic_hex));
        assert_eq!(before, file_listing(&root)?);
        assert!(!root.join("sync/identity.key").exists());

        let probe_report: serde_json::Value = serde_json::from_str(&probe_stdout)?;
        let probed_rv = &probe_report["discoveryPlan"]["privateRendezvous"];
        assert_eq!(probed_rv["probeStatus"], "probed");
        assert_eq!(probed_rv["servers"][0]["peer"], rv_id);
        assert_eq!(probed_rv["servers"][0]["status"], "reachable");
        assert!(probed_rv["servers"][0]["rttMicros"].is_u64());
        assert_eq!(
            probe_report["relay"]["observedPublicRelayContact"],
            "unknown"
        );
        Ok(())
    };
    let result = run_checks();
    stop(&mut rv_server);
    result?;

    // Probing a silent UDP loopback endpoint reports unreachable cleanly.
    let dead_addr = silent_udp_addr()?;
    let unreachable_report = succeed(&[
        "sync",
        "doctor",
        root_str,
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        topic_key_str,
        "--rendezvous-peer",
        &dummy_peer,
        "--rendezvous-addr",
        &dead_addr,
        "--probe",
        "--probe-timeout-ms",
        "600",
        "--json",
    ])?;
    let dead_rv = &unreachable_report["discoveryPlan"]["privateRendezvous"];
    assert_eq!(dead_rv["probeStatus"], "probed");
    assert_eq!(dead_rv["servers"][0]["status"], "unreachable");
    assert!(dead_rv["servers"][0]["reason"].is_string());
    Ok(())
}
