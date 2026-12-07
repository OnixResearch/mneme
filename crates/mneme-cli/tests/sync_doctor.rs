//! Subprocess tests for `mneme sync doctor`, the private-only relay policy,
//! and key-admission policy checks.

use std::io::{Read as _, Write as _};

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
    init_workspace(root)?;
    let docs = root.join("working/docs");
    std::fs::create_dir_all(&docs)?;
    let note = format!(
        "= Vault note\n\n{}\n\n{SECRET}\n",
        mneme_core::fixtures::ASSERTED_SENTENCE
    );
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

/// A loopback listener that counts the TCP connections it accepts and,
/// when `answer_ping` is set, answers every HTTP request the way an Iroh
/// relay answers `GET /ping`: `200 OK` with `Access-Control-Allow-Origin: *`.
struct Listener {
    url: String,
    accepted: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Listener {
    fn spawn(answer_ping: bool) -> Result<Self, Box<dyn std::error::Error>> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let accepted = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counter = std::sync::Arc::clone(&accepted);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if answer_ping {
                    answer(stream);
                }
            }
        });
        Ok(Self { url, accepted })
    }

    fn accepted(&self) -> u64 {
        // Let a connection still in the accept queue be counted.
        std::thread::sleep(std::time::Duration::from_millis(200));
        self.accepted.load(std::sync::atomic::Ordering::SeqCst)
    }
}

fn answer(mut stream: std::net::TcpStream) {
    if stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .is_err()
    {
        return;
    }
    let mut request = Vec::new();
    let mut chunk = [0_u8; 512];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(chunk.get(..read).unwrap_or_default()),
        }
    }
    let response = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    if stream.write_all(response.as_bytes()).is_err() {
        // The client hung up; it has its answer or does not want it.
    }
}

/// Every file below `root`, relative, with its length.
fn file_listing(
    root: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, u64>, Box<dyn std::error::Error>> {
    let mut files = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(root)?.to_string_lossy().into_owned();
                files.insert(relative, entry.metadata()?.len());
            }
        }
    }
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
    assert_eq!(report["schema"], "mneme.sync.doctor.v2");
    assert_eq!(report["identity"]["ready"], true);
    assert_eq!(report["identity"]["nodeId"], node);
    assert_eq!(report["probeIdentity"], "ephemeral-diagnostic");
    assert_eq!(report["discovery"], "offline");
    assert_eq!(report["relay"]["mode"], "disabled");
    assert_eq!(report["relay"]["relayPolicy"], "public_forbidden");
    // No probe endpoint ran, so nothing was observed either way.
    assert_eq!(report["relay"]["observedPublicRelayContact"], "unknown");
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
fn private_only_unusable_relay_fails_closed_and_observes_no_public_relay() -> TestResult {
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
    assert_eq!(probe["tcpConnect"]["status"], "unreachable");
    assert_eq!(probe["relayProbe"]["probe"], "http_ping");
    assert_eq!(report["relay"]["selection"], "fail_closed_blocked");
    assert_eq!(
        trimmed(&report["relay"]["selectedRelay"]),
        Some(relay.as_str())
    );
    assert_eq!(report["relay"]["observedPublicRelayContact"], "none");
    assert_eq!(report["path"]["status"], "unreachable");
    assert_eq!(report["path"]["peer"], peer);
    assert_eq!(report["path"]["route"]["source"], "explicit");
    assert_eq!(
        trimmed(&report["path"]["route"]["relayUrls"][0]),
        Some(relay.as_str())
    );
    Ok(())
}

#[test]
fn a_bare_tcp_listener_is_not_selected_over_a_relay_that_answers() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let bare = Listener::spawn(false)?;
    let relay = Listener::spawn(true)?;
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
        &relay.url,
        "--probe-timeout-ms",
        "1500",
        "--json",
    ])?;
    let probes = &report["relay"]["relayUrls"];
    assert_eq!(probes[0]["status"], "unusable");
    assert_eq!(probes[1]["tcpConnect"]["status"], "reachable");
    assert_eq!(probes[1]["relayProbe"]["status"], "unreachable");
    assert_eq!(probes[1]["status"], "unusable");
    assert_eq!(probes[2]["relayProbe"]["status"], "reachable");
    assert!(probes[2]["relayProbe"]["rttMicros"].is_u64());
    assert_eq!(probes[2]["status"], "usable");
    assert_eq!(report["relay"]["selection"], "private");
    assert_eq!(
        trimmed(&report["relay"]["selectedRelay"]),
        Some(relay.url.as_str())
    );
    assert_eq!(report["path"]["status"], "not_probed");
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
    assert_eq!(report["relay"]["selectedRelay"], serde_json::Value::Null);
    assert_eq!(report["relay"]["relayPolicy"], "public_permitted");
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
        for (root, peer, label) in [(&source, &dest_id, "dest"), (&dest, &source_id, "source")] {
            succeed(&[
                "sync",
                "peer",
                "allow",
                path_str(root)?,
                "--peer",
                peer,
                "--label",
                label,
                "--scope",
                "project:cedar",
            ])?;
        }
        Ok(Self {
            dir,
            source,
            dest,
            source_id,
        })
    }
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

/// A private-only pull from the served peer at `addr` through `peer_relay`.
fn private_only_pull<'a>(
    dest: &'a str,
    peer: &'a str,
    addr: &'a str,
    private: &'a str,
    peer_relay: &'a str,
) -> Vec<&'a str> {
    vec![
        "sync",
        "pull",
        dest,
        "--peer",
        peer,
        "--scope",
        "project:cedar",
        "--peer-addr",
        addr,
        "--relay-mode",
        "private-only",
        "--relay-url",
        private,
        "--peer-relay",
        peer_relay,
    ]
}

/// The pull, refused and permitted, against a private-only server, then a
/// control: private-preferred does not restrict `--peer-relay`, and Iroh
/// dials the peer relay it names. Returns the refused pull's stderr and the
/// permitted pull's report.
fn private_only_pulls(
    pair: &PeerPair,
    ready_file: &std::path::Path,
    private: &str,
    public: &str,
    control: &str,
) -> Result<(String, serde_json::Value), Box<dyn std::error::Error>> {
    let ready = wait_ready(ready_file).ok_or("serve never became ready")?;
    let addr = ready["addrs"][0].as_str().ok_or("ready addr")?;
    let dest = path_str(&pair.dest)?;
    let refused = refuse(&private_only_pull(
        dest,
        &pair.source_id,
        addr,
        private,
        public,
    ))?;
    let permitted = succeed(&private_only_pull(
        dest,
        &pair.source_id,
        addr,
        private,
        private,
    ))?;
    let mut preferred = private_only_pull(dest, &pair.source_id, addr, private, control);
    if let Some(mode) = preferred.iter_mut().find(|arg| **arg == "private-only") {
        *mode = "private-preferred";
    }
    succeed(&preferred)?;
    Ok((refused, permitted))
}

#[test]
fn private_only_serve_and_pull_never_contact_an_unlisted_relay() -> TestResult {
    let pair = PeerPair::new()?;
    let private = Listener::spawn(true)?;
    let public = Listener::spawn(true)?;
    let control = Listener::spawn(true)?;
    let ready_file = pair.dir.path().join("ready.json");
    let bootstrap = refuse(&[
        "sync",
        "serve",
        path_str(&pair.source)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        &private.url,
        "--bootstrap",
        &pair.source_id,
    ])?;
    assert!(bootstrap.contains("drop --bootstrap"), "{bootstrap}");
    let mut serve = spawn_serve(
        &pair.source,
        &ready_file,
        &["--relay-mode", "private-only", "--relay-url", &private.url],
    )?;
    let pulled = private_only_pulls(&pair, &ready_file, &private.url, &public.url, &control.url);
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

    fn write_policy(&self, max_peers: u64, rate: u64) -> TestResult {
        let policy = serde_json::json!({
            "enrolledEndpoints": [self.enrolled, self.banned, self.device],
            "bannedEndpoints": [self.banned],
            "maxPeersPerEndpoint": max_peers,
            "rateLimitKibPerSec": rate,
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
    fixture.write_policy(4, 512)?;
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
    assert_eq!(report["relay"]["observedPublicRelayContact"], "none");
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
        fixture.write_policy(max_peers, rate)?;
        let stderr = refuse(&fixture.args(&fixture.enrolled)?)?;
        assert!(stderr.contains(message), "{max_peers}/{rate}: {stderr}");
    }
    fixture.write_policy(64, 4_194_303)?;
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
    fixture.write_policy(4, 512)?;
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
    assert_eq!(report["relay"]["observedPublicRelayContact"], "none");
    Ok(())
}
