//! Subprocess integration tests for `mneme sync ticket`, `mneme sync ping`,
//! and `mneme sync doctor --ticket` / `--ping` (Wave 11: `iroh-tickets 1.0`,
//! `iroh-ping 1.0`, `n0-watcher 1.0`).

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Note plaintext that must never appear in any ticket, ping, or doctor output.
const SECRET: &str = "orchid-ticket-SECRET-9e2a4b plaintext that must stay inside the vault";
/// Length of a prefix slice checked when verifying no secret key leaks into output.
const SECRET_PREFIX_CHARS: usize = 16;
/// Maximum number of readiness polling iterations while waiting for `sync serve`.
const READY_POLL_ATTEMPTS: usize = 200;
/// Delay between readiness file polls in milliseconds.
const READY_POLL_SLEEP_MS: u64 = 50;
/// Bounded lifetime in seconds for test `sync serve` subprocesses.
const SERVE_MAX_SECONDS: &str = "30";
/// Bit width of one RFC 4648 Base32 character.
const BASE32_BITS: u8 = 5;
/// Bit width of one byte.
const BYTE_BITS: u8 = 8;
/// Alphabet offset where Base32 digits `'2'..='7'` start.
const BASE32_DIGIT_OFFSET: u8 = 26;
/// Mask for extracting a 5-bit Base32 digit.
const BASE32_DIGIT_MASK: u32 = 0x1f;
/// Mask for extracting one byte from a bit accumulator.
const BYTE_MASK: u32 = 0xff;
/// Padding size exceeding `MAX_IDENTITY_FILE_BYTES` (256).
const OVERSIZED_IDENTITY_PADDING: usize = 300;
/// World-readable Unix file mode used to test fail-closed key permission checks.
#[cfg(unix)]
const WORLD_READABLE_MODE: u32 = 0o644;

struct ChildGuard {
    child: std::process::Child,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.child.kill().is_err() {
            // Child already exited before cleanup.
        }
        if self.child.wait().is_err() {
            // Child already reaped before cleanup.
        }
    }
}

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

fn succeed_json(args: &[&str]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let output = mneme(args)?;
    assert!(
        output.status.success(),
        "{args:?} failed: {}",
        text(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn succeed_text(args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = mneme(args)?;
    assert!(
        output.status.success(),
        "{args:?} failed: {}",
        text(&output.stderr)
    );
    Ok(text(&output.stdout))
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
    let init = succeed_json(&["workspace", "init", path_str(root)?])?;
    Ok(init["revision"].as_str().ok_or("init revision")?.to_owned())
}

fn init_secret_workspace(root: &std::path::Path, key: &str) -> TestResult {
    let revision = init_workspace(root)?;
    assert!(!revision.is_empty(), "init reported no revision");
    let docs = root.join("working/docs");
    std::fs::create_dir_all(&docs)?;
    let note = format!(
        "= Vault note\n\n{}\n\n{SECRET}\n",
        mneme_core::fixtures::ASSERTED_SENTENCE
    );
    assert!(note.contains(SECRET), "note must carry sentinel plaintext");
    std::fs::write(docs.join("vault-note.adoc"), note)?;
    succeed_json(&[
        "document",
        "import",
        path_str(root)?,
        "docs/vault-note.adoc",
        "--scope",
        "project:cedar",
        "--actor",
        "ticket-test-author",
        "--idempotency-key",
        key,
    ])?;
    Ok(())
}

fn init_identity(root: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    let identity = succeed_json(&["sync", "identity", path_str(root)?])?;
    Ok(identity["nodeId"].as_str().ok_or("nodeId")?.to_owned())
}

fn spawn_offline_server(
    root: &std::path::Path,
    ready_file: &std::path::Path,
) -> Result<(ChildGuard, serde_json::Value), Box<dyn std::error::Error>> {
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            path_str(root)?,
            "--scope",
            "project:cedar",
            "--discovery",
            "offline",
            "--ready-file",
            path_str(ready_file)?,
            "--max-seconds",
            SERVE_MAX_SECONDS,
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let guard = ChildGuard { child };
    for _ in 0..READY_POLL_ATTEMPTS {
        if let Ok(bytes) = std::fs::read(ready_file)
            && let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&bytes)
        {
            return Ok((guard, parsed));
        }
        std::thread::sleep(std::time::Duration::from_millis(READY_POLL_SLEEP_MS));
    }
    Err("sync serve did not publish ready file in time".into())
}

fn assert_no_secret_leak(output: &str, secret_hex: &str) {
    assert!(!output.contains(SECRET), "leaked note plaintext");
    assert!(
        !output.contains(mneme_core::fixtures::ASSERTED_SENTENCE),
        "leaked fixture plaintext"
    );
    let trimmed = secret_hex.trim();
    assert!(!trimmed.is_empty(), "secret hex must not be empty");
    assert!(!output.contains(trimmed), "leaked full secret key hex");
    if let Some(prefix) = trimmed.get(..SECRET_PREFIX_CHARS) {
        assert!(!output.contains(prefix), "leaked secret key hex prefix");
    }
}

fn write_restricted_key_file(path: &std::path::Path, hex_key: &str) -> TestResult {
    std::fs::write(path, format!("{hex_key}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let perms = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(path, perms)?;
    }
    Ok(())
}

fn decode_base32_nopad(input: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for byte in input.bytes() {
        let digit = match byte {
            b'a'..=b'z' => byte - b'a',
            b'2'..=b'7' => (byte - b'2') + BASE32_DIGIT_OFFSET,
            _ => return Err("invalid base32 char".into()),
        };
        buffer = (buffer << BASE32_BITS) | u32::from(digit);
        bits += BASE32_BITS;
        if bits >= BYTE_BITS {
            bits -= BYTE_BITS;
            let value = u8::try_from((buffer >> bits) & BYTE_MASK)?;
            out.push(value);
            buffer &= (1_u32 << bits) - 1;
        }
    }
    Ok(out)
}

fn encode_base32_nopad(bytes: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for &byte in bytes {
        buffer = (buffer << BYTE_BITS) | u32::from(byte);
        bits += BYTE_BITS;
        while bits >= BASE32_BITS {
            bits -= BASE32_BITS;
            let index = usize::try_from((buffer >> bits) & BASE32_DIGIT_MASK)?;
            out.push(char::from(ALPHABET[index]));
        }
    }
    if bits > 0 {
        let index = usize::try_from((buffer << (BASE32_BITS - bits)) & BASE32_DIGIT_MASK)?;
        out.push(char::from(ALPHABET[index]));
    }
    Ok(out)
}

fn replace_subslice(haystack: &mut [u8], needle: &[u8], replacement: &[u8]) -> bool {
    assert_eq!(needle.len(), replacement.len());
    let Some(pos) = haystack
        .windows(needle.len())
        .position(|window| window == needle)
    else {
        return false;
    };
    haystack[pos..pos + needle.len()].copy_from_slice(replacement);
    true
}

#[test]
fn ticket_mint_and_inspect_round_trip_text_and_json_without_leaking_secrets() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    init_secret_workspace(&root, "ticket-roundtrip")?;
    let node_id = init_identity(&root)?;
    let secret_hex = std::fs::read_to_string(root.join("sync/identity.key"))?;

    // 1. Mint canonical bare text ticket.
    let bare_stdout = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--addr",
        "127.0.0.1:41234",
    ])?;
    let bare_ticket = bare_stdout
        .strip_suffix('\n')
        .ok_or("ticket output missing trailing newline")?;
    assert!(
        bare_ticket.starts_with(mneme_sync::PAIRING_TICKET_KIND),
        "ticket must start with canonical mnemepair prefix"
    );
    assert!(
        bare_ticket
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'2'..=b'7')),
        "ticket must be strict lowercase Base32"
    );
    assert_no_secret_leak(bare_ticket, &secret_hex);

    // 2. Mint JSON ticket with multiple scopes (sorted canonically).
    let minted = succeed_json(&[
        "sync",
        "ticket",
        "mint",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--scope",
        "project:alpha",
        "--discovery",
        "offline",
        "--addr",
        "127.0.0.1:41234",
        "--json",
    ])?;
    let minted_text = serde_json::to_string(&minted)?;
    assert_no_secret_leak(&minted_text, &secret_hex);
    assert_eq!(minted["schema"], "mneme.sync.ticket.v1");
    assert_eq!(minted["version"], 1);
    assert_eq!(minted["endpointId"], node_id);
    assert_eq!(
        minted["scopes"],
        serde_json::json!(["project:alpha", "project:cedar"])
    );
    assert_eq!(minted["addrs"], serde_json::json!(["127.0.0.1:41234"]));
    assert_eq!(minted["discovery"]["mode"], "offline");
    assert_eq!(minted["relay"]["mode"], "disabled");
    let issued_at = minted["issuedAtUnixSecs"]
        .as_u64()
        .ok_or("issuedAtUnixSecs")?;
    assert!(issued_at > 0, "issuedAtUnixSecs must be positive");
    let vault_id = minted["vaultId"].as_str().ok_or("vaultId")?.to_owned();
    let json_ticket = minted["ticket"].as_str().ok_or("ticket")?.to_owned();

    // 3. Inspect JSON round-trip with --expected-vault-id.
    let inspected = succeed_json(&[
        "sync",
        "ticket",
        "inspect",
        &json_ticket,
        "--expected-vault-id",
        &vault_id,
        "--json",
    ])?;
    assert_eq!(inspected["schema"], "mneme.sync.ticket.v1");
    assert_eq!(inspected["ticket"], json_ticket);
    assert_eq!(inspected["vaultId"], vault_id);
    assert_eq!(inspected["endpointId"], node_id);
    assert_eq!(
        inspected["scopes"],
        serde_json::json!(["project:alpha", "project:cedar"])
    );
    assert_eq!(inspected["issuedAtUnixSecs"], issued_at);
    assert_no_secret_leak(&serde_json::to_string(&inspected)?, &secret_hex);

    // 4. Inspect text output.
    let inspect_text = succeed_text(&["sync", "ticket", "inspect", bare_ticket])?;
    assert!(inspect_text.contains(&format!("vaultId: {vault_id}")));
    assert!(inspect_text.contains(&format!("endpointId: {node_id}")));
    assert!(inspect_text.contains("discovery.mode: offline"));
    assert_no_secret_leak(&inspect_text, &secret_hex);

    // 5. Blinded-DHT and private-rendezvous tickets never leak namespace_key or topic_key.
    let ns_key_hex = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";
    let ns_key_path = dir.path().join("namespace.key");
    write_restricted_key_file(&ns_key_path, ns_key_hex)?;
    let blinded = succeed_json(&[
        "sync",
        "ticket",
        "mint",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "blinded-dht",
        "--namespace-key-file",
        path_str(&ns_key_path)?,
        "--json",
    ])?;
    assert_eq!(blinded["discovery"]["mode"], "blinded-dht");
    assert_no_secret_leak(&serde_json::to_string(&blinded)?, ns_key_hex);

    let topic_key_hex = "aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899";
    let topic_key_path = dir.path().join("topic.key");
    write_restricted_key_file(&topic_key_path, topic_key_hex)?;
    let rdv = succeed_json(&[
        "sync",
        "ticket",
        "mint",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        path_str(&topic_key_path)?,
        "--rendezvous-peer",
        &node_id,
        "--rendezvous-addr",
        "127.0.0.1:41999",
        "--json",
    ])?;
    assert_eq!(rdv["discovery"]["mode"], "private-rendezvous");
    assert!(
        rdv["discovery"]["topicTag"].as_str().is_some(),
        "private rendezvous ticket carries one-way topicTag"
    );
    assert_no_secret_leak(&serde_json::to_string(&rdv)?, topic_key_hex);
    Ok(())
}

#[test]
fn ticket_inspect_rejects_malformed_uppercase_and_cross_vault_tickets() -> TestResult {
    let dir = tempfile::tempdir()?;
    let vault_a = dir.path().join("vault-a");
    let vault_b = dir.path().join("vault-b");
    init_secret_workspace(&vault_a, "ticket-reject-a")?;
    init_secret_workspace(&vault_b, "ticket-reject-b")?;
    let _ = init_identity(&vault_a)?;
    let _ = init_identity(&vault_b)?;

    let minted_a = succeed_json(&[
        "sync",
        "ticket",
        "mint",
        path_str(&vault_a)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--json",
    ])?;
    let minted_b = succeed_json(&[
        "sync",
        "ticket",
        "mint",
        path_str(&vault_b)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--json",
    ])?;
    let ticket_a = minted_a["ticket"].as_str().ok_or("ticket_a")?;
    let vault_id_b = minted_b["vaultId"].as_str().ok_or("vault_id_b")?;

    let malformed_err = refuse(&["sync", "ticket", "inspect", "not-a-valid-ticket"])?;
    assert!(!malformed_err.is_empty());

    let uppercase_ticket = ticket_a.to_ascii_uppercase();
    let uppercase_err = refuse(&["sync", "ticket", "inspect", &uppercase_ticket])?;
    assert!(!uppercase_err.is_empty());

    let padded_ticket = format!("{ticket_a}\n");
    let padded_err = refuse(&["sync", "ticket", "inspect", &padded_ticket])?;
    assert!(!padded_err.is_empty());

    // Mixed-case Base32 payload (canonical prefix, single uppercased payload char).
    let payload_start = mneme_sync::PAIRING_TICKET_KIND.len();
    let mut mixed_chars: Vec<char> = ticket_a.chars().collect();
    let mut flipped = false;
    for ch in mixed_chars.iter_mut().skip(payload_start) {
        if ch.is_ascii_lowercase() {
            *ch = ch.to_ascii_uppercase();
            flipped = true;
            break;
        }
    }
    assert!(
        flipped,
        "ticket payload must contain an alphabetic base32 char"
    );
    let mixed_ticket: String = mixed_chars.into_iter().collect();
    let mixed_err = refuse(&["sync", "ticket", "inspect", &mixed_ticket])?;
    assert!(!mixed_err.is_empty());

    // Unknown ticket version (first wire byte = 2 -> "mnemepairaiaaaaaa").
    let unknown_version_err = refuse(&["sync", "ticket", "inspect", "mnemepairaiaaaaaa"])?;
    assert!(
        unknown_version_err.contains("unsupported pairing ticket version"),
        "expected unsupported version error, got: {unknown_version_err}"
    );

    // Unsafe relay URLs embedded on the wire (credentials and query string).
    let relay_mint = succeed_json(&[
        "sync",
        "ticket",
        "mint",
        path_str(&vault_a)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        "http://127.0.0.1:19991/",
        "--json",
    ])?;
    let relay_ticket = relay_mint["ticket"].as_str().ok_or("relay_ticket")?;
    let relay_payload = relay_ticket
        .strip_prefix(mneme_sync::PAIRING_TICKET_KIND)
        .ok_or("relay_ticket prefix")?;
    let safe_url_bytes = b"http://127.0.0.1:19991/";

    let mut cred_bytes = decode_base32_nopad(relay_payload)?;
    assert!(
        replace_subslice(&mut cred_bytes, safe_url_bytes, b"http://u:p@127.0.0.1:9/"),
        "safe relay URL must appear in encoded payload"
    );
    let cred_ticket = format!(
        "{}{}",
        mneme_sync::PAIRING_TICKET_KIND,
        encode_base32_nopad(&cred_bytes)?
    );
    let cred_err = refuse(&["sync", "ticket", "inspect", &cred_ticket])?;
    assert!(!cred_err.is_empty());

    let mut query_bytes = decode_base32_nopad(relay_payload)?;
    assert!(
        replace_subslice(&mut query_bytes, safe_url_bytes, b"http://127.0.0.1:1/?a=b"),
        "safe relay URL must appear in encoded payload"
    );
    let query_ticket = format!(
        "{}{}",
        mneme_sync::PAIRING_TICKET_KIND,
        encode_base32_nopad(&query_bytes)?
    );
    let query_err = refuse(&["sync", "ticket", "inspect", &query_ticket])?;
    assert!(!query_err.is_empty());

    let cross_vault_err = refuse(&[
        "sync",
        "ticket",
        "inspect",
        ticket_a,
        "--expected-vault-id",
        vault_id_b,
    ])?;
    assert!(
        cross_vault_err.contains("does not match expected vault"),
        "expected cross-vault error, got: {cross_vault_err}"
    );

    let private_ambient_err = refuse(&[
        "sync",
        "ticket",
        "mint",
        path_str(&vault_a)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        "https://relay.example.internal",
        "--discovery",
        "mdns",
    ])?;
    assert!(private_ambient_err.contains("private-only"));

    // Public n0.iroh.link relay refused under private-only.
    let public_n0_err = refuse(&[
        "sync",
        "ticket",
        "mint",
        path_str(&vault_a)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        "https://use1-1.relay.n0.iroh.link/",
    ])?;
    assert!(
        public_n0_err.contains("public n0 relay"),
        "expected public n0 refusal, got: {public_n0_err}"
    );

    // Unlisted --rendezvous-relay refused under private-only.
    let node_a = minted_a["endpointId"].as_str().ok_or("endpointId")?;
    let topic_key_path = dir.path().join("rdv-topic.key");
    write_restricted_key_file(
        &topic_key_path,
        "223344556677889900aabbccddeeff11223344556677889900aabbccddeeff11",
    )?;
    let unlisted_rdv_err = refuse(&[
        "sync",
        "ticket",
        "mint",
        path_str(&vault_a)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        "https://relay-a.example.internal/",
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        path_str(&topic_key_path)?,
        "--rendezvous-peer",
        node_a,
        "--rendezvous-relay",
        "https://relay-b.example.internal/",
    ])?;
    assert!(
        unlisted_rdv_err.contains("private-only"),
        "expected unlisted rendezvous relay refusal, got: {unlisted_rdv_err}"
    );

    // `ticket mint` never creates identity.key on missing identity or invalid workspace.
    let no_id = dir.path().join("no-identity-vault");
    init_workspace(&no_id)?;
    let missing_id_err = refuse(&[
        "sync",
        "ticket",
        "mint",
        path_str(&no_id)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ])?;
    assert!(
        missing_id_err.contains("device identity not initialized"),
        "expected uninitialized identity error, got: {missing_id_err}"
    );
    assert!(
        !no_id.join("sync/identity.key").exists(),
        "ticket mint must never create identity.key"
    );

    let nonexistent_root = dir.path().join("does-not-exist");
    let invalid_root_err = refuse(&[
        "sync",
        "ticket",
        "mint",
        path_str(&nonexistent_root)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ])?;
    assert!(!invalid_root_err.is_empty());
    assert!(
        !nonexistent_root.join("sync/identity.key").exists(),
        "ticket mint must never create identity.key for an invalid workspace"
    );
    Ok(())
}

#[test]
fn sync_ping_live_allowlisted_succeeds_and_ephemeral_rejected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let server = dir.path().join("server");
    let client = dir.path().join("client");
    let unrelated = dir.path().join("unrelated");
    let no_id = dir.path().join("no-id");
    let ready_file = dir.path().join("server-ready.json");

    init_secret_workspace(&server, "ping-server")?;
    init_secret_workspace(&unrelated, "ping-unrelated")?;
    init_workspace(&no_id)?;

    let server_id = init_identity(&server)?;
    let client_id = init_identity(&client)?;

    succeed_json(&[
        "sync",
        "peer",
        "allow",
        path_str(&server)?,
        "--peer",
        &client_id,
        "--scope",
        "project:cedar",
    ])?;
    succeed_json(&[
        "sync",
        "peer",
        "allow",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--scope",
        "project:cedar",
    ])?;

    let (_server_guard, ready) = spawn_offline_server(&server, &ready_file)?;
    let server_addr = ready["addrs"][0]
        .as_str()
        .ok_or("server ready addr")?
        .to_owned();
    let server_vault_id = ready["vaultId"]
        .as_str()
        .ok_or("server ready vaultId")?
        .to_owned();

    // Pull once into client so client shares server's canonical vault_id.
    let pulled = succeed_json(&[
        "sync",
        "pull",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--peer-addr",
        &server_addr,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ])?;
    assert_eq!(pulled["vaultId"], server_vault_id);

    // 1. Allowlisted peer ping using default device identity succeeds and updates metrics + watcher.
    let client_secret_hex = std::fs::read_to_string(client.join("sync/identity.key"))?;
    let ping_ok = succeed_json(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--peer-addr",
        &server_addr,
        "--discovery",
        "offline",
        "--json",
    ])?;
    assert_no_secret_leak(&serde_json::to_string(&ping_ok)?, &client_secret_hex);
    assert_eq!(ping_ok["schema"], "mneme.sync.ping.v1");
    assert_eq!(ping_ok["peer"], server_id);
    assert_eq!(ping_ok["identity"], "device");
    assert_eq!(ping_ok["localEndpointId"], client_id);
    assert_eq!(ping_ok["status"], "ok");
    assert!(ping_ok["rttMicros"].as_u64().is_some());
    assert!(ping_ok["rttMillis"].as_u64().is_some());
    assert_eq!(ping_ok["pingsSent"], 1);
    assert_eq!(ping_ok["connectedPeers"], serde_json::json!([server_id]));

    let ping_text = succeed_text(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--peer-addr",
        &server_addr,
        "--discovery",
        "offline",
    ])?;
    assert_no_secret_leak(&ping_text, &client_secret_hex);
    assert!(ping_text.contains("status: ok"));

    // 2. Ping targeting canonical VaultPairingTicket (vault match validated + direct addr populated).
    let ticket_stdout = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&server)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--addr",
        &server_addr,
    ])?;
    let server_ticket = ticket_stdout.trim_end_matches('\n');
    let ping_ticket_ok = succeed_json(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--ticket",
        server_ticket,
        "--json",
    ])?;
    assert_no_secret_leak(&serde_json::to_string(&ping_ticket_ok)?, &client_secret_hex);
    assert_eq!(ping_ticket_ok["schema"], "mneme.sync.ping.v1");
    assert_eq!(ping_ticket_ok["status"], "ok");
    assert_eq!(ping_ticket_ok["peer"], server_id);
    assert_eq!(ping_ticket_ok["ticketVaultId"], server_vault_id);
    assert_eq!(ping_ticket_ok["pingsSent"], 1);
    assert_eq!(
        ping_ticket_ok["connectedPeers"],
        serde_json::json!([server_id])
    );

    // 3. Unauthorized ephemeral peer fails with structured JSON and non-zero exit.
    let ephemeral_output = mneme(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--peer-addr",
        &server_addr,
        "--discovery",
        "offline",
        "--ephemeral",
        "--json",
    ])?;
    assert!(
        !ephemeral_output.status.success(),
        "ephemeral unauthorized ping must fail"
    );
    let ephemeral_json: serde_json::Value = serde_json::from_slice(&ephemeral_output.stdout)?;
    assert_no_secret_leak(&serde_json::to_string(&ephemeral_json)?, &client_secret_hex);
    assert_eq!(ephemeral_json["schema"], "mneme.sync.ping.v1");
    assert_eq!(ephemeral_json["identity"], "ephemeral");
    assert_eq!(
        ephemeral_json["status"], "rejected",
        "ephemeral unauthorized ping must report status=rejected: {ephemeral_json}"
    );
    assert_eq!(ephemeral_json["pingsSent"], 0);
    assert_eq!(ephemeral_json["connectedPeers"], serde_json::json!([]));
    assert!(
        ephemeral_json["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty()),
        "failed ping must include a non-empty reason"
    );

    // 4. Cross-vault ticket rejected fail-closed.
    let cross_err = refuse(&[
        "sync",
        "ping",
        path_str(&unrelated)?,
        "--ticket",
        server_ticket,
        "--ephemeral",
        "--json",
    ])?;
    assert!(cross_err.contains("does not match expected vault"));

    // 5. Missing device identity fails cleanly and never creates identity.key.
    let missing_id_err = refuse(&[
        "sync",
        "ping",
        path_str(&no_id)?,
        "--peer",
        &server_id,
        "--peer-addr",
        &server_addr,
        "--discovery",
        "offline",
        "--json",
    ])?;
    assert!(missing_id_err.contains("device identity not found"));
    assert!(
        !no_id.join("sync/identity.key").exists(),
        "sync ping must never create an identity key"
    );

    // 6. PrivateOnly confinement rejects unlisted relay URLs & ambient discovery in tickets,
    //    and explicit `--discovery offline --ticket` refuses ticket relay URLs without probing.
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let listener_url = format!("http://{}/", listener.local_addr()?);
    let private_ticket_out = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&server)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        &listener_url,
    ])?;
    let private_ticket = private_ticket_out.trim_end_matches('\n');
    let confined_err = refuse(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--ticket",
        private_ticket,
        "--relay-mode",
        "private-only",
        "--relay-url",
        "http://127.0.0.1:19992",
        "--json",
    ])?;
    assert!(
        confined_err.contains("is not one of the --relay-url private relays"),
        "private-only must refuse unlisted ticket relay URL, got: {confined_err}"
    );

    let offline_relay_err = refuse(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--ticket",
        private_ticket,
        "--discovery",
        "offline",
        "--json",
    ])?;
    assert!(
        offline_relay_err.contains("--peer-relay needs relays"),
        "explicit --discovery offline must refuse ticket relay URLs without probing, got: {offline_relay_err}"
    );
    match listener.accept() {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        Ok(_) => return Err("offline --ticket must never probe the ticket relay URL".into()),
        Err(error) => return Err(error.into()),
    }

    let ambient_ticket_out = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&server)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "mdns",
        "--addr",
        &server_addr,
    ])?;
    let ambient_ticket = ambient_ticket_out.trim_end_matches('\n');
    let ambient_private_err = refuse(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--ticket",
        ambient_ticket,
        "--relay-mode",
        "private-only",
        "--relay-url",
        "http://127.0.0.1:19992",
        "--json",
    ])?;
    assert!(
        ambient_private_err.contains("private-only refuses --discovery mdns"),
        "private-only ping must refuse ambient discovery in ticket, got: {ambient_private_err}"
    );

    // 7. Boundary `--timeout-ms` values (0 and 10001) are refused by clap.
    let zero_timeout_err = refuse(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--discovery",
        "offline",
        "--timeout-ms",
        "0",
    ])?;
    assert!(!zero_timeout_err.is_empty());

    let over_timeout_err = refuse(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--discovery",
        "offline",
        "--timeout-ms",
        "10001",
    ])?;
    assert!(!over_timeout_err.is_empty());

    // 8. Identity file hardening: reject symlink, oversized, and world-readable identity.key.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let symlink_state = dir.path().join("state-symlink");
        std::fs::create_dir_all(&symlink_state)?;
        std::os::unix::fs::symlink(
            client.join("sync/identity.key"),
            symlink_state.join("identity.key"),
        )?;
        let symlink_err = refuse(&[
            "sync",
            "ping",
            path_str(&client)?,
            "--state-dir",
            path_str(&symlink_state)?,
            "--peer",
            &server_id,
            "--discovery",
            "offline",
        ])?;
        assert!(!symlink_err.is_empty());
        assert_no_secret_leak(&symlink_err, &client_secret_hex);

        let world_state = dir.path().join("state-world");
        std::fs::create_dir_all(&world_state)?;
        let world_key = world_state.join("identity.key");
        std::fs::write(&world_key, &client_secret_hex)?;
        std::fs::set_permissions(
            &world_key,
            std::fs::Permissions::from_mode(WORLD_READABLE_MODE),
        )?;
        let world_err = refuse(&[
            "sync",
            "ping",
            path_str(&client)?,
            "--state-dir",
            path_str(&world_state)?,
            "--peer",
            &server_id,
            "--discovery",
            "offline",
        ])?;
        assert!(
            world_err.contains("world-accessible"),
            "expected world-accessible refusal, got: {world_err}"
        );
        assert_no_secret_leak(&world_err, &client_secret_hex);
    }

    let oversized_state = dir.path().join("state-oversized");
    std::fs::create_dir_all(&oversized_state)?;
    let oversized_key = oversized_state.join("identity.key");
    let padded = format!(
        "{}{}",
        client_secret_hex.trim(),
        " ".repeat(OVERSIZED_IDENTITY_PADDING)
    );
    write_restricted_key_file(&oversized_key, &padded)?;
    let oversized_err = refuse(&[
        "sync",
        "ping",
        path_str(&client)?,
        "--state-dir",
        path_str(&oversized_state)?,
        "--peer",
        &server_id,
        "--discovery",
        "offline",
    ])?;
    assert!(
        oversized_err.contains("larger than 256 bytes"),
        "expected oversized key refusal, got: {oversized_err}"
    );
    assert_no_secret_leak(&oversized_err, &client_secret_hex);
    Ok(())
}

#[test]
fn sync_doctor_ticket_round_trip_cross_vault_rejection_and_ping() -> TestResult {
    let dir = tempfile::tempdir()?;
    let server = dir.path().join("server");
    let client = dir.path().join("client");
    let unrelated = dir.path().join("unrelated");
    let ready_file = dir.path().join("doctor-server-ready.json");

    init_secret_workspace(&server, "doctor-ticket-server")?;
    init_secret_workspace(&unrelated, "doctor-ticket-unrelated")?;

    let server_id = init_identity(&server)?;
    let client_id = init_identity(&client)?;

    succeed_json(&[
        "sync",
        "peer",
        "allow",
        path_str(&server)?,
        "--peer",
        &client_id,
        "--scope",
        "project:cedar",
    ])?;
    succeed_json(&[
        "sync",
        "peer",
        "allow",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--scope",
        "project:cedar",
    ])?;

    let (_server_guard, ready) = spawn_offline_server(&server, &ready_file)?;
    let server_addr = ready["addrs"][0]
        .as_str()
        .ok_or("server ready addr")?
        .to_owned();
    let server_vault_id = ready["vaultId"]
        .as_str()
        .ok_or("server ready vaultId")?
        .to_owned();

    let _pulled = succeed_json(&[
        "sync",
        "pull",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--peer-addr",
        &server_addr,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ])?;

    let ticket_stdout = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&server)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
        "--addr",
        &server_addr,
    ])?;
    let server_ticket = ticket_stdout.trim_end_matches('\n');

    // 1. `sync doctor --ticket` decodes, validates vault match, and dials automatically.
    let report = succeed_json(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--ticket",
        server_ticket,
        "--json",
    ])?;
    let report_text = serde_json::to_string(&report)?;
    assert!(!report_text.contains(SECRET), "doctor leaked note text");
    assert_eq!(report["schema"], "mneme.sync.doctor.v3");
    assert_eq!(report["path"]["peer"], server_id);
    assert_eq!(report["path"]["status"], "direct");
    assert_eq!(report["path"]["route"]["addrCount"], 1);
    assert_eq!(report["path"]["ticket"]["vaultId"], server_vault_id);
    assert_eq!(
        report["path"]["ticket"]["scopes"],
        serde_json::json!(["project:cedar"])
    );
    assert!(
        report["path"].get("ping").is_none(),
        "path.ping must be absent unless --ping was passed"
    );

    // 2. `sync doctor --ticket --ping` runs a bounded read-only iroh-ping probe with ephemeral key.
    let report_with_ping = succeed_json(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--ticket",
        server_ticket,
        "--ping",
        "--json",
    ])?;
    assert_eq!(report_with_ping["path"]["peer"], server_id);
    assert_eq!(report_with_ping["path"]["status"], "direct");
    assert_eq!(
        report_with_ping["path"]["ping"]["status"], "rejected",
        "ephemeral doctor --ping must report status=rejected on unauthorized server: {report_with_ping}"
    );
    assert_eq!(report_with_ping["path"]["ping"]["pingsSent"], 0);
    assert_eq!(
        report_with_ping["path"]["ping"]["connectedPeers"],
        serde_json::json!([])
    );
    assert!(
        report_with_ping["path"]["ping"]["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );

    // 3. `sync doctor --ticket --ping` never creates identity.key when state dir has no identity.
    let empty_state = dir.path().join("doctor-empty-state");
    std::fs::create_dir_all(&empty_state)?;
    std::fs::copy(
        client.join("sync/state.json"),
        empty_state.join("state.json"),
    )?;
    let no_id_report = succeed_json(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--state-dir",
        path_str(&empty_state)?,
        "--ticket",
        server_ticket,
        "--ping",
        "--json",
    ])?;
    assert_eq!(no_id_report["identity"]["ready"], false);
    assert!(
        !empty_state.join("identity.key").exists(),
        "doctor --ticket --ping must never create identity.key"
    );

    // 4. `doctor --ticket` under `--relay-mode private-only` rejects unlisted relays & ambient discovery,
    //    and explicit `--discovery offline` refuses ticket relay URLs without probing.
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let listener_url = format!("http://{}/", listener.local_addr()?);
    let private_ticket_out = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&server)?,
        "--scope",
        "project:cedar",
        "--relay-mode",
        "private-only",
        "--relay-url",
        &listener_url,
    ])?;
    let private_ticket = private_ticket_out.trim_end_matches('\n');
    let doc_unlisted_err = refuse(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--ticket",
        private_ticket,
        "--relay-mode",
        "private-only",
        "--relay-url",
        "http://127.0.0.1:19992",
        "--json",
    ])?;
    assert!(
        doc_unlisted_err.contains("is not one of the --relay-url private relays"),
        "doctor private-only must refuse unlisted ticket relay, got: {doc_unlisted_err}"
    );

    let doc_offline_err = refuse(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--ticket",
        private_ticket,
        "--discovery",
        "offline",
        "--json",
    ])?;
    assert!(
        doc_offline_err.contains("--peer-relay needs relays"),
        "doctor --discovery offline must refuse ticket relay URLs without probing, got: {doc_offline_err}"
    );
    match listener.accept() {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        Ok(_) => return Err("doctor --discovery offline must never probe ticket relay".into()),
        Err(error) => return Err(error.into()),
    }

    let ambient_ticket_out = succeed_text(&[
        "sync",
        "ticket",
        "mint",
        path_str(&server)?,
        "--scope",
        "project:cedar",
        "--discovery",
        "mdns",
        "--addr",
        &server_addr,
    ])?;
    let ambient_ticket = ambient_ticket_out.trim_end_matches('\n');
    let doc_ambient_err = refuse(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--ticket",
        ambient_ticket,
        "--relay-mode",
        "private-only",
        "--relay-url",
        "http://127.0.0.1:19992",
        "--json",
    ])?;
    assert!(
        doc_ambient_err.contains("private-only refuses --discovery mdns"),
        "doctor private-only must refuse ambient discovery in ticket, got: {doc_ambient_err}"
    );

    // 5. Cross-vault ticket is refused fail-closed by `sync doctor`.
    let cross_err = refuse(&[
        "sync",
        "doctor",
        path_str(&unrelated)?,
        "--ticket",
        server_ticket,
        "--json",
    ])?;
    assert!(cross_err.contains("does not match expected vault"));

    // 6. `--peer` and `--ticket` are mutually exclusive; `--ping` requires a target.
    let conflict_err = refuse(&[
        "sync",
        "doctor",
        path_str(&client)?,
        "--peer",
        &server_id,
        "--ticket",
        server_ticket,
    ])?;
    assert!(!conflict_err.is_empty());

    let missing_target_err = refuse(&["sync", "doctor", path_str(&client)?, "--ping"])?;
    assert!(!missing_target_err.is_empty());
    Ok(())
}
