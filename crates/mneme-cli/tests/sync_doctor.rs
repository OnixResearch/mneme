//! Subprocess tests for `mneme sync doctor`, the private-only relay policy,
//! and key-admission policy checks.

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

#[test]
fn doctor_reports_head_and_sync_state_without_note_plaintext() -> TestResult {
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
    assert_eq!(report["schema"], "mneme.sync.doctor.v1");
    assert_eq!(report["identity"]["ready"], true);
    assert_eq!(report["identity"]["nodeId"], node);
    assert_eq!(report["discovery"], "offline");
    assert_eq!(report["relay"]["mode"], "disabled");
    assert_eq!(report["relay"]["publicRelayContacted"], false);
    assert_eq!(report["path"]["status"], "offline_local_only");
    assert_eq!(report["workspace"]["revision"], status["revision"]);
    assert_eq!(
        report["workspace"]["headRevisionDigest"],
        status["headRevisionDigest"]
    );
    assert_eq!(report["workspace"]["sequence"], status["sequence"]);
    assert!(report["workspace"]["eligibilityGeneration"].is_u64());
    assert_eq!(report["sync"]["vaultId"], status["vaultId"]);
    assert_eq!(report["sync"]["scope"]["scope"], "project:cedar");
    assert!(report["sync"]["scope"]["rbsrItemCount"].as_u64() > Some(0));
    let fingerprint = report["sync"]["scope"]["rbsrRootFingerprint"]
        .as_str()
        .ok_or("fingerprint")?;
    assert_eq!(fingerprint.len(), 64);

    let plain = mneme(&args[..args.len() - 1])?;
    assert!(plain.status.success(), "text doctor failed");
    let plain_text = text(&plain.stdout);
    assert_no_plaintext(&plain_text);
    assert!(plain_text.contains("path.status: offline_local_only"));
    Ok(())
}

#[test]
fn doctor_never_writes_to_the_workspace() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let before = succeed(&["sync", "status", path_str(&root)?])?;
    succeed(&["sync", "doctor", path_str(&root)?, "--json"])?;
    let after = succeed(&["sync", "status", path_str(&root)?])?;
    assert_eq!(before["revision"], after["revision"]);
    assert_eq!(before["identity"], serde_json::Value::Null);
    assert_eq!(after["identity"], serde_json::Value::Null);
    Ok(())
}

#[test]
fn private_only_unreachable_relay_fails_closed_without_public_relays() -> TestResult {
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
        "--probe-timeout-ms",
        "1000",
        "--json",
    ])?;
    assert_eq!(report["relay"]["mode"], "private-only");
    assert_eq!(report["relay"]["relayUrls"][0]["status"], "unreachable");
    assert_eq!(report["relay"]["relayUrls"][0]["probe"], "tcp_connect");
    assert_eq!(report["relay"]["selection"], "fail_closed_blocked");
    assert_eq!(
        report["relay"]["selectedRelay"]
            .as_str()
            .map(|url| url.trim_end_matches('/')),
        Some(relay.as_str())
    );
    assert_eq!(report["relay"]["publicRelayContacted"], false);
    assert_eq!(report["path"]["status"], "unreachable");
    assert_eq!(report["path"]["peer"], peer);
    Ok(())
}

#[test]
fn private_relay_listener_is_reachable_with_measured_rtt() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let relay = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let unreachable = format!("http://127.0.0.1:{}", closed_port()?);
    let report = succeed(&[
        "sync",
        "doctor",
        path_str(&root)?,
        "--relay-mode",
        "private-only",
        "--relay-url",
        &unreachable,
        "--relay-url",
        &relay,
        "--json",
    ])?;
    drop(listener);
    let probes = &report["relay"]["relayUrls"];
    assert_eq!(probes[0]["status"], "unreachable");
    assert_eq!(probes[1]["status"], "reachable");
    assert!(probes[1]["rttMicros"].is_u64());
    assert_eq!(report["relay"]["selection"], "private");
    assert_eq!(
        report["relay"]["selectedRelay"]
            .as_str()
            .map(|url| url.trim_end_matches('/')),
        Some(relay.as_str())
    );
    assert_eq!(report["relay"]["publicRelayContacted"], false);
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
    assert_eq!(report["relay"]["publicRelayContacted"], false);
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
    assert!(scheme.contains("must use http or https"), "{scheme}");
    let credentials = doctor(&[
        "--relay-mode",
        "private-only",
        "--relay-url",
        "https://user:pw@relay.example",
    ])?;
    assert!(credentials.contains("credentials"), "{credentials}");
    let orphan = doctor(&["--relay-url", "https://relay.example"])?;
    assert!(orphan.contains("--relay-mode"), "{orphan}");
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

struct AdmissionFixture {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    policy: std::path::PathBuf,
    enrolled: String,
    banned: String,
    stranger: String,
}

impl AdmissionFixture {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("vault");
        init_workspace(&root)?;
        let enrolled = node_id(&dir.path().join("enrolled"))?;
        let banned = node_id(&dir.path().join("banned"))?;
        let stranger = node_id(&dir.path().join("stranger"))?;
        let policy = dir.path().join("admission.json");
        Ok(Self {
            _dir: dir,
            root,
            policy,
            enrolled,
            banned,
            stranger,
        })
    }

    fn write_policy(&self, max_peers: u64, rate: u64) -> TestResult {
        let policy = serde_json::json!({
            "enrolledEndpoints": [self.enrolled, self.banned],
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
    assert_eq!(policy["enrolledCount"], 2);
    assert_eq!(policy["bannedCount"], 1);
    assert_eq!(policy["rateLimitKibPerSec"], 512);
    assert_eq!(report["path"]["admission"]["localAllowlist"], "not_allowed");
    assert_eq!(report["relay"]["publicRelayContacted"], false);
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

#[test]
fn doctor_dials_a_serving_peer_directly_and_measures_rtt() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source");
    let dest = dir.path().join("dest");
    init_secret_workspace(&source)?;
    init_workspace(&dest)?;
    let ready_file = dir.path().join("ready.json");
    let dest_str = path_str(&dest)?;
    let mut serve = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            path_str(&source)?,
            "--scope",
            "project:cedar",
            "--discovery",
            "offline",
            "--max-seconds",
            "20",
            "--ready-file",
            path_str(&ready_file)?,
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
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
    assert!(report["path"]["rttMicros"].is_u64());
    assert_eq!(report["relay"]["publicRelayContacted"], false);
    Ok(())
}
