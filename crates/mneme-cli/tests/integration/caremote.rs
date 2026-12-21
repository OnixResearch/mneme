//! End-to-end CLI tests for `mneme sync remote` (`CaRemote`: encrypted S3 + `iroh-blobs`),
//! erasure-barrier non-resurrection across historical restores/pulls, lazy hydration
//! (live `iroh-blobs` peer + encrypted S3 fallback), and fail-closed tamper rejection.

#![allow(unknown_lints, no_unwrap, assertion_density)] // test/fixture code fails by panic, not a production path
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/fixture code fails by panic, not a production path

const MOCK_S3_ACCESS_KEY: &str = "MNEMETESTACCESSKEY01";
const MOCK_S3_SECRET_KEY: &str = "mneme-test-mock-secret-key-for-local-sigv4";
const MOCK_S3_REGION: &str = "us-east-1";
const MOCK_S3_BUCKET: &str = "mneme-ca-cli-test";
const LARGE_TEXT_REPEATS: usize = 16_000;
const BINARY_BLOB_BYTES: usize = 131_072;
const SCHEMA_V2: u32 = 2;
const SENSITIVE_MARKER: &str = "TOP_SECRET_ERASE_ME_CANARY_987654321";
const SURVIVING_MARKER: &str = "SURVIVING_ARCHIVE_PAYLOAD_MARKER_12345";
const READY_WAIT_POLLS: usize = 150;
const READY_POLL_MILLIS: u64 = 100;

fn repository() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run_cli(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .current_dir(repository())
        .output()
        .expect("run mneme CLI")
}

fn run_cli_with_env(args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"));
    cmd.args(args).current_dir(repository());
    for &(key, val) in envs {
        cmd.env(key, val);
    }
    cmd.output().expect("run mneme CLI with env")
}

fn stdout_str(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn parse_stdout_json(output: &std::process::Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "expected success, got {:?}\nstdout: {}\nstderr: {}",
        output.status,
        stdout_str(output),
        stderr_str(output)
    );
    serde_json::from_str(&stdout_str(output)).expect("valid JSON stdout")
}

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn ws_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn build_large_compressible_text() -> Vec<u8> {
    let line = format!(
        "= Mneme Archival Section\n\n{SURVIVING_MARKER} deterministic archival payload line.\n"
    );
    let mut out = Vec::with_capacity(line.len().saturating_mul(LARGE_TEXT_REPEATS));
    for _ in 0..LARGE_TEXT_REPEATS {
        out.extend_from_slice(line.as_bytes());
    }
    out
}

fn build_pseudo_random_binary() -> Vec<u8> {
    let mut out = Vec::with_capacity(BINARY_BLOB_BYTES);
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    while out.len() < BINARY_BLOB_BYTES {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(BINARY_BLOB_BYTES);
    out
}

struct MultiBlobVault {
    vault_id: String,
    large_text_digest: mneme_core::ContentDigest,
    large_text_bytes: Vec<u8>,
    binary_digest: mneme_core::ContentDigest,
    binary_bytes: Vec<u8>,
    sensitive_record_id: mneme_core::RecordId,
    sensitive_digest: mneme_core::ContentDigest,
}

fn create_multi_blob_vault(root: &std::path::Path) -> MultiBlobVault {
    let mut workspace = mneme_store::Workspace::create(root, ws_config()).expect("create ws");
    let genesis = workspace.current_revision().expect("genesis");
    let records: Vec<mneme_store::RecordDraft> = mneme_core::fixtures::fixture_batch()
        .iter()
        .map(|record| mneme_store::RecordDraft {
            schema_version: record.schema_version,
            kind: record.kind,
            record_id: record.record_id,
            revision_id: record.revision_id,
            predecessor: record.predecessor,
            scope: record.scope.clone(),
            payload: record.payload.clone(),
        })
        .collect();
    let _base = workspace
        .commit(mneme_store::CommitCommand {
            base: genesis,
            actor: "caremote-test".to_owned(),
            scope: scope(),
            idempotency_key: "base-fixture".to_owned(),
            records,
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec(),
                mneme_core::Symbol::from("text/asciidoc"),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit base");

    let large_text_bytes = build_large_compressible_text();
    let large_text_digest = commit_source_blob(
        &mut workspace,
        "large-text",
        mneme_core::RecordId::from_bytes([0x21; 16]),
        mneme_core::RevisionId::from_bytes([0x22; 16]),
        "notes/large.adoc",
        "text/asciidoc",
        large_text_bytes.clone(),
    );

    let binary_bytes = build_pseudo_random_binary();
    let binary_digest = commit_source_blob(
        &mut workspace,
        "binary-attachment",
        mneme_core::RecordId::from_bytes([0x31; 16]),
        mneme_core::RevisionId::from_bytes([0x32; 16]),
        "attachments/sample.bin",
        "application/octet-stream",
        binary_bytes.clone(),
    );

    let sensitive_record_id = mneme_core::RecordId::from_bytes([0x41; 16]);
    let sensitive_bytes = format!("= Sensitive\n\n{SENSITIVE_MARKER}\n").into_bytes();
    let sensitive_digest = commit_source_blob(
        &mut workspace,
        "sensitive-note",
        sensitive_record_id,
        mneme_core::RevisionId::from_bytes([0x42; 16]),
        "notes/sensitive.adoc",
        "text/asciidoc",
        sensitive_bytes,
    );

    let vault_id = workspace.genesis_revision().expect("genesis").to_hex();
    MultiBlobVault {
        vault_id,
        large_text_digest,
        large_text_bytes,
        binary_digest,
        binary_bytes,
        sensitive_record_id,
        sensitive_digest,
    }
}

fn commit_source_blob(
    workspace: &mut mneme_store::Workspace,
    idempotency_key: &str,
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    path_hint: &str,
    media_type: &str,
    bytes: Vec<u8>,
) -> mneme_core::ContentDigest {
    let digest = mneme_core::ContentDigest::of_source_bytes(&bytes);
    let retained =
        mneme_core::RetainedSource::new(digest, bytes.len() as u64, media_type).expect("retained");
    let base = workspace.current_revision().expect("base");
    let draft = mneme_store::RecordDraft {
        schema_version: SCHEMA_V2,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("content"),
                mneme_core::SourceContent::Retained(retained).to_value(),
            ),
            (
                mneme_core::Symbol::from("acquisition"),
                mneme_core::Value::symbol("authored"),
            ),
            (
                mneme_core::Symbol::from("path-hint"),
                mneme_core::Value::string(path_hint),
            ),
        ]),
    };
    let _outcome = workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "caremote-test".to_owned(),
            scope: scope(),
            idempotency_key: idempotency_key.to_owned(),
            records: vec![draft],
            source_blobs: vec![mneme_store::SourceBlobDraft::inline(
                bytes,
                mneme_core::Symbol::from(media_type),
            )],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit source");
    digest
}

fn commit_erasure_barrier(
    root: &std::path::Path,
    target: mneme_core::RecordId,
    digest: mneme_core::ContentDigest,
) {
    let mut workspace = mneme_store::Workspace::open(root, ws_config()).expect("open ws");
    let base = workspace.current_revision().expect("head");
    let next_gen = workspace.eligibility_generation().expect("gen") + 1;
    let _outcome = workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "caremote-test".to_owned(),
            scope: scope(),
            idempotency_key: "forget-sensitive-note".to_owned(),
            records: Vec::new(),
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: Some(mneme_store::RetentionCommit {
                operation_id: "op-forget-sensitive".to_owned(),
                operation_kind: "forget".to_owned(),
                policy_version: "1".to_owned(),
                selectors: Vec::new(),
                suppressions: vec![mneme_store::RetentionSuppression {
                    operation_id: "op-forget-sensitive".to_owned(),
                    target,
                    revision: None,
                    target_kind: "source-revision".to_owned(),
                    mode: mneme_store::SuppressionMode::Forgotten,
                    content_digest: Some(digest),
                    generation: next_gen,
                }],
                locations: Vec::new(),
                retained_metadata: Vec::new(),
            }),
        })
        .expect("commit forget");
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

fn assert_no_sqlite_paths_in_dir(dir: &std::path::Path) {
    if !dir.exists() {
        return;
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).expect("read dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            let lower = path.to_string_lossy().to_ascii_lowercase();
            assert!(!lower.contains("ledger.sqlite"), "forbidden path: {lower}");
            assert!(!lower.ends_with(".sqlite"), "forbidden path: {lower}");
            assert!(!lower.ends_with(".sqlite3"), "forbidden path: {lower}");
            assert!(!lower.ends_with("-wal"), "forbidden path: {lower}");
            assert!(!lower.ends_with("-shm"), "forbidden path: {lower}");
            if path.is_dir() {
                stack.push(path);
            }
        }
    }
}

mod mock_s3 {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::{MOCK_S3_ACCESS_KEY, MOCK_S3_BUCKET, MOCK_S3_REGION};

    const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;
    const READ_BUF_BYTES: usize = 16 * 1024;
    const HEADER_SEP_LEN: usize = 4;
    const LIST_PAGE_SIZE: usize = 2;

    #[derive(Default)]
    pub struct MockS3State {
        pub objects: std::collections::BTreeMap<String, Vec<u8>>,
        pub sigv4_headers_seen: u64,
        pub put_count: u64,
        pub precondition_412_count: u64,
    }

    pub struct MockS3Server {
        pub endpoint_url: String,
        pub state: std::sync::Arc<std::sync::Mutex<MockS3State>>,
        shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl MockS3Server {
        pub fn start() -> Self {
            let state = std::sync::Arc::new(std::sync::Mutex::new(MockS3State::default()));
            let state_bg = std::sync::Arc::clone(&state);
            let (addr_tx, addr_rx) = std::sync::mpsc::sync_channel(1);
            let (shutdown_tx, mut shutdown_rx) = tokio::sync::oneshot::channel();
            let thread = std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("mock s3 runtime");
                rt.block_on(async move {
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                        .await
                        .expect("bind mock s3");
                    let addr = listener.local_addr().expect("local addr");
                    addr_tx.send(addr).expect("send addr");
                    let mut conn_tasks = tokio::task::JoinSet::new();
                    loop {
                        while conn_tasks.try_join_next().is_some() {}
                        tokio::select! {
                            _ = &mut shutdown_rx => break,
                            accepted = listener.accept() => {
                                let Ok((socket, _)) = accepted else { break; };
                                let st = std::sync::Arc::clone(&state_bg);
                                conn_tasks.spawn(async move {
                                    handle_conn(socket, st).await;
                                });
                            }
                        }
                    }
                    conn_tasks.abort_all();
                    while conn_tasks.join_next().await.is_some() {}
                });
            });
            let addr = addr_rx.recv().expect("receive mock s3 addr");
            Self {
                endpoint_url: format!("http://{addr}"),
                state,
                shutdown_tx: Some(shutdown_tx),
                thread: Some(thread),
            }
        }
    }

    impl Drop for MockS3Server {
        fn drop(&mut self) {
            if let Some(tx) = self.shutdown_tx.take() {
                let _sent = tx.send(());
            }
            if let Some(handle) = self.thread.take() {
                let _joined = handle.join();
            }
        }
    }

    async fn handle_conn(
        mut socket: tokio::net::TcpStream,
        state: std::sync::Arc<std::sync::Mutex<MockS3State>>,
    ) {
        loop {
            let Some((method, target, headers, body)) = read_http_request(&mut socket).await else {
                break;
            };
            let auth = headers
                .get("authorization")
                .map(String::as_str)
                .unwrap_or("");
            let expected_scope = format!("/{MOCK_S3_REGION}/s3/aws4_request");
            let sigv4_ok = auth.starts_with("AWS4-HMAC-SHA256 ")
                && auth.contains(MOCK_S3_ACCESS_KEY)
                && auth.contains(&expected_scope)
                && headers.contains_key("x-amz-date")
                && headers.contains_key("x-amz-content-sha256");
            if !sigv4_ok {
                let _written =
                    write_http_response(&mut socket, 403, "text/plain", b"bad sigv4").await;
                break;
            }
            state.lock().unwrap().sigv4_headers_seen += 1;

            let (path_part, query_part) = target
                .split_once('?')
                .map_or((target.as_str(), ""), |(p, q)| (p, q));
            let bucket_prefix = format!("/{MOCK_S3_BUCKET}");
            if path_part == bucket_prefix || path_part == format!("{bucket_prefix}/") {
                if method == "GET" {
                    let params = parse_query(query_part);
                    let list_prefix = params.get("prefix").map(String::as_str).unwrap_or("");
                    let start_after = params
                        .get("continuation-token")
                        .and_then(|tok| tok.parse::<usize>().ok())
                        .unwrap_or(0);
                    let keys: Vec<String> = {
                        let guard = state.lock().unwrap();
                        guard
                            .objects
                            .keys()
                            .filter(|key| key.starts_with(list_prefix))
                            .cloned()
                            .collect()
                    };
                    let slice = if start_after < keys.len() {
                        &keys[start_after..]
                    } else {
                        &[]
                    };
                    let page = &slice[..slice.len().min(LIST_PAGE_SIZE)];
                    let next_index = start_after + page.len();
                    let is_truncated = next_index < keys.len();
                    let mut xml = String::from(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult>",
                    );
                    xml.push_str(if is_truncated {
                        "<IsTruncated>true</IsTruncated>"
                    } else {
                        "<IsTruncated>false</IsTruncated>"
                    });
                    if is_truncated {
                        xml.push_str(&format!(
                            "<NextContinuationToken>{next_index}</NextContinuationToken>"
                        ));
                    }
                    for key in page {
                        xml.push_str("<Contents><Key>");
                        xml.push_str(key);
                        xml.push_str("</Key></Contents>");
                    }
                    xml.push_str("</ListBucketResult>");
                    if write_http_response(&mut socket, 200, "application/xml", xml.as_bytes())
                        .await
                        .is_err()
                    {
                        break;
                    }
                    continue;
                }
                let _written =
                    write_http_response(&mut socket, 400, "text/plain", b"bad method").await;
                break;
            }

            let Some(raw_key) = path_part.strip_prefix(&format!("{bucket_prefix}/")) else {
                let _written =
                    write_http_response(&mut socket, 404, "text/plain", b"no bucket").await;
                break;
            };
            let key = percent_decode(raw_key);
            match method.as_str() {
                "HEAD" => {
                    let exists = state.lock().unwrap().objects.contains_key(&key);
                    let status = if exists { 200 } else { 404 };
                    if write_http_response(&mut socket, status, "application/octet-stream", b"")
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                "GET" => {
                    let found = state.lock().unwrap().objects.get(&key).cloned();
                    let (status, payload) = match found {
                        Some(bytes) => (200, bytes),
                        None => (404, b"not found".to_vec()),
                    };
                    if write_http_response(
                        &mut socket,
                        status,
                        "application/octet-stream",
                        &payload,
                    )
                    .await
                    .is_err()
                    {
                        break;
                    }
                }
                "PUT" => {
                    let if_none_match = headers
                        .get("if-none-match")
                        .is_some_and(|val| val.trim() == "*");
                    let status = {
                        let mut guard = state.lock().unwrap();
                        guard.put_count += 1;
                        if if_none_match && guard.objects.contains_key(&key) {
                            guard.precondition_412_count += 1;
                            412
                        } else {
                            guard.objects.insert(key, body);
                            200
                        }
                    };
                    if write_http_response(&mut socket, status, "text/plain", b"")
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                _ => {
                    let _written =
                        write_http_response(&mut socket, 400, "text/plain", b"unsupported").await;
                    break;
                }
            }
        }
    }

    async fn read_http_request(
        socket: &mut tokio::net::TcpStream,
    ) -> Option<(
        String,
        String,
        std::collections::BTreeMap<String, String>,
        Vec<u8>,
    )> {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; READ_BUF_BYTES];
        let header_end = loop {
            if let Some(pos) = buf.windows(HEADER_SEP_LEN).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
            let n = socket.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.len() > MAX_REQUEST_BYTES {
                return None;
            }
        };
        let head = std::str::from_utf8(&buf[..header_end]).ok()?;
        let mut lines = head.split("\r\n");
        let request_line = lines.next()?;
        let mut parts = request_line.split_whitespace();
        let method = parts.next()?.to_owned();
        let target = parts.next()?.to_owned();
        let mut headers = std::collections::BTreeMap::new();
        for line in lines {
            if let Some((name, val)) = line.split_once(':') {
                headers.insert(name.trim().to_ascii_lowercase(), val.trim().to_owned());
            }
        }
        let content_len = headers
            .get("content-length")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let body_start = header_end + HEADER_SEP_LEN;
        let total_needed = body_start + content_len;
        if total_needed > MAX_REQUEST_BYTES {
            return None;
        }
        while buf.len() < total_needed {
            let n = socket.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = buf[body_start..total_needed].to_vec();
        Some((method, target, headers, body))
    }

    async fn write_http_response(
        socket: &mut tokio::net::TcpStream,
        status: u16,
        content_type: &str,
        body: &[u8],
    ) -> std::io::Result<()> {
        let reason = match status {
            200 => "OK",
            400 => "Bad Request",
            403 => "Forbidden",
            404 => "Not Found",
            412 => "Precondition Failed",
            _ => "Error",
        };
        let header = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
            body.len()
        );
        socket.write_all(header.as_bytes()).await?;
        socket.write_all(body).await?;
        socket.flush().await
    }

    fn parse_query(query: &str) -> std::collections::BTreeMap<String, String> {
        let mut map = std::collections::BTreeMap::new();
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            if let Some((k, v)) = pair.split_once('=') {
                map.insert(percent_decode(k), percent_decode(v));
            }
        }
        map
    }

    fn percent_decode(raw: &str) -> String {
        let bytes = raw.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut idx = 0;
        while idx < bytes.len() {
            if bytes[idx] == b'%'
                && idx + 2 < bytes.len()
                && let (Some(hi), Some(lo)) = (
                    char::from(bytes[idx + 1]).to_digit(16),
                    char::from(bytes[idx + 2]).to_digit(16),
                )
                && let Ok(decoded) = u8::try_from((hi << 4) | lo)
            {
                out.push(decoded);
                idx += 3;
                continue;
            }
            out.push(bytes[idx]);
            idx += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

#[test]
fn cli_remote_s3_encrypted_roundtrip_erasure_barrier_and_tamper_rejection() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    let enc_key_path = dir.path().join("remote-enc.key");
    let wrong_key_path = dir.path().join("wrong-enc.key");
    let vault = create_multi_blob_vault(&source);
    let server = mock_s3::MockS3Server::start();

    let s3_envs = [
        ("MNEME_S3_ACCESS_KEY_ID", MOCK_S3_ACCESS_KEY),
        ("MNEME_S3_SECRET_ACCESS_KEY", MOCK_S3_SECRET_KEY),
    ];

    // 1. Generate client-side AEAD encryption key via CLI; verify stdout leaks zero key material.
    let keygen_out = run_cli(&[
        "sync",
        "remote",
        "keygen",
        "--out",
        enc_key_path.to_str().unwrap(),
    ]);
    let keygen_json = parse_stdout_json(&keygen_out);
    assert_eq!(keygen_json["schema"], "mneme.sync.remote.keygen.v1");
    assert_eq!(keygen_json["keyBytes"], 32);
    let key_text = std::fs::read_to_string(&enc_key_path).expect("read key");
    assert!(!stdout_str(&keygen_out).contains(key_text.trim()));

    let wrong_keygen = run_cli(&[
        "sync",
        "remote",
        "keygen",
        "--out",
        wrong_key_path.to_str().unwrap(),
    ]);
    assert!(wrong_keygen.status.success());

    // 2. Push snapshot #1 (multi-blob vault, client-side AEAD + Zstd) to encrypted S3.
    let push_s1 = run_cli_with_env(
        &[
            "sync",
            "remote",
            "push",
            source.to_str().unwrap(),
            "--scope",
            "project:cedar",
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let push_s1_json = parse_stdout_json(&push_s1);
    assert_eq!(push_s1_json["schema"], "mneme.sync.remote.push.v1");
    assert_eq!(push_s1_json["backend"], "s3");
    assert_eq!(push_s1_json["vaultId"], vault.vault_id);
    assert_eq!(push_s1_json["encrypted"], true);
    assert_eq!(push_s1_json["zstdForText"], true);
    assert!(push_s1_json["blobsUploaded"].as_u64().unwrap() >= 5);
    assert_eq!(push_s1_json["blobsDeduplicated"], 0);
    let signer_id = push_s1_json["signer"].as_str().unwrap().to_owned();
    let manifest_s1_key = push_s1_json["manifestKey"].as_str().unwrap().to_owned();
    let manifest_s1_digest = push_s1_json["manifestDigest"].as_str().unwrap().to_owned();

    // Verify S3 objects: zero SQLite files, every blob encrypted with MNCAENC1, zero plaintext leaks.
    {
        let guard = server.state.lock().unwrap();
        assert!(guard.sigv4_headers_seen > 0);
        for (key, value) in &guard.objects {
            let lower = key.to_ascii_lowercase();
            assert!(!lower.contains("ledger.sqlite"), "forbidden S3 key: {key}");
            assert!(!lower.ends_with(".sqlite3"), "forbidden S3 key: {key}");
            assert!(!lower.ends_with("-wal"), "forbidden S3 key: {key}");
            assert!(!lower.ends_with("-shm"), "forbidden S3 key: {key}");
            if key.starts_with("blobs/") {
                assert!(
                    value.starts_with(mneme_sync::ENCRYPTED_BLOB_MAGIC),
                    "S3 blob {key} must be MNCAENC1-encrypted"
                );
                assert!(!contains_subslice(value, SURVIVING_MARKER.as_bytes()));
                assert!(!contains_subslice(value, SENSITIVE_MARKER.as_bytes()));
            }
        }
    }

    // 3. Native idempotent re-push deduplicates all blobs and preserves original manifest across timestamp drift.
    let push_dup = run_cli_with_env(
        &[
            "sync",
            "remote",
            "push",
            source.to_str().unwrap(),
            "--scope",
            "project:cedar",
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let push_dup_json = parse_stdout_json(&push_dup);
    assert_eq!(push_dup_json["alreadyPresent"], true);
    assert_eq!(push_dup_json["manifestKey"], manifest_s1_key);
    assert_eq!(push_dup_json["manifestDigest"], manifest_s1_digest);
    assert_eq!(push_dup_json["blobsUploaded"], 0);
    assert!(push_dup_json["blobsDeduplicated"].as_u64().unwrap() >= 5);

    // 3b. Conflicting signer re-pushing the same revision fails closed.
    let rogue_identity_path = dir.path().join("rogue-identity.key");
    let rogue_secret_hex = format!("{}\n", mneme_core::encode_hex_bytes(&[0x77_u8; 32]));
    std::fs::write(&rogue_identity_path, rogue_secret_hex).expect("write rogue identity");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&rogue_identity_path, std::fs::Permissions::from_mode(0o600))
            .expect("chmod rogue identity");
    }
    let rogue_repush = run_cli_with_env(
        &[
            "sync",
            "remote",
            "push",
            source.to_str().unwrap(),
            "--scope",
            "project:cedar",
            "--identity",
            rogue_identity_path.to_str().unwrap(),
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    assert!(!rogue_repush.status.success());

    // 4. Verify S3 remote snapshot #1 end-to-end.
    let verify_s1 = run_cli_with_env(
        &[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let verify_s1_json = parse_stdout_json(&verify_s1);
    assert_eq!(verify_s1_json["healthy"], true);
    assert_eq!(verify_s1_json["manifestDigest"], manifest_s1_digest);
    assert_eq!(verify_s1_json["blobsVerified"], push_s1_json["blobCount"]);

    // 5. Commit erasure barrier on sensitive note, then push snapshot #2 (gen=2).
    commit_erasure_barrier(&source, vault.sensitive_record_id, vault.sensitive_digest);
    let push_s2 = run_cli_with_env(
        &[
            "sync",
            "remote",
            "push",
            source.to_str().unwrap(),
            "--scope",
            "project:cedar",
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let push_s2_json = parse_stdout_json(&push_s2);
    assert_eq!(push_s2_json["alreadyPresent"], false);
    assert_eq!(push_s2_json["eligibilityGeneration"], 2);
    assert!(push_s2_json["blobsDeduplicated"].as_u64().unwrap() >= 3);

    // 6. List manifests with --trusted-signer verification (paginated across LIST_PAGE_SIZE=2).
    let list_out = run_cli_with_env(
        &[
            "sync",
            "remote",
            "list",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
        ],
        &s3_envs,
    );
    let list_json = parse_stdout_json(&list_out);
    assert_eq!(list_json["count"], 2);
    assert_eq!(list_json["manifests"][0]["manifestKey"], manifest_s1_key);
    assert_eq!(list_json["manifests"][0]["trusted"], true);

    // 7. Restore HISTORICAL snapshot #1 onto a fresh node and confirm erasure barrier holds!
    let restored_dir = dir.path().join("restored-s3-historical");
    let restore_out = run_cli_with_env(
        &[
            "sync",
            "remote",
            "restore",
            restored_dir.to_str().unwrap(),
            "--vault-id",
            &vault.vault_id,
            "--manifest-key",
            &manifest_s1_key,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let restore_json = parse_stdout_json(&restore_out);
    assert_eq!(restore_json["verifyHealthy"], true);
    assert_eq!(restore_json["manifestKey"], manifest_s1_key);
    assert_eq!(restore_json["manifestDigest"], manifest_s1_digest);
    assert_eq!(restore_json["suppressionLedgersScanned"], 2);
    assert!(
        restore_json["effectiveEligibilityGeneration"]
            .as_u64()
            .unwrap()
            >= 2
    );

    // Run `mneme workspace verify` (full mode by default) on the restored node.
    let ws_verify = run_cli(&["workspace", "verify", restored_dir.to_str().unwrap()]);
    assert!(
        ws_verify.status.success(),
        "workspace verify stderr: {}",
        stderr_str(&ws_verify)
    );

    // Confirm surviving blobs match byte-for-byte, and forgotten sensitive note is NOT resurrected.
    let restored_ws =
        mneme_store::Workspace::open_read_only(&restored_dir, ws_config()).expect("open restored");
    let restored_large =
        mneme_store::payload::read(&restored_dir, vault.large_text_digest).expect("read large");
    assert_eq!(restored_large, vault.large_text_bytes);
    let restored_bin =
        mneme_store::payload::read(&restored_dir, vault.binary_digest).expect("read bin");
    assert_eq!(restored_bin, vault.binary_bytes);
    assert!(
        mneme_store::payload::read(&restored_dir, vault.sensitive_digest).is_err(),
        "erased blob must NOT be resurrected when restoring pre-erasure snapshot #1"
    );
    let snapshot = restored_ws.snapshot().expect("snapshot");
    let has_sensitive_record = snapshot
        .records
        .iter()
        .any(|record| record.record_id == vault.sensitive_record_id);
    assert!(
        !has_sensitive_record,
        "erased record must NOT be resurrected when restoring pre-erasure snapshot #1"
    );
    drop(restored_ws);

    // 8. Incremental `pull` into existing workspace (and idempotent re-pull).
    let pull_again = run_cli_with_env(
        &[
            "sync",
            "remote",
            "pull",
            restored_dir.to_str().unwrap(),
            "--vault-id",
            &vault.vault_id,
            "--manifest-key",
            &manifest_s1_key,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let pull_again_json = parse_stdout_json(&pull_again);
    assert_eq!(pull_again_json["verifyHealthy"], true);
    assert_eq!(pull_again_json["disposition"], "already-up-to-date");
    assert!(mneme_store::payload::read(&restored_dir, vault.sensitive_digest).is_err());

    // 9. Fail-closed negative security checks:
    // (a) Untrusted signer rejected.
    let rogue_signer = iroh::SecretKey::from_bytes(&[0x99; 32])
        .public()
        .to_string();
    let untrusted = run_cli_with_env(
        &[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &rogue_signer,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    assert!(!untrusted.status.success());

    // (b) Missing encryption key rejected (refuses plaintext downgrade / decrypt without key).
    let missing_key = run_cli_with_env(
        &[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
        ],
        &s3_envs,
    );
    assert!(!missing_key.status.success());

    // (c) Wrong encryption key rejected.
    let wrong_key = run_cli_with_env(
        &[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            wrong_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    assert!(!wrong_key.status.success());

    // (d) Tampered encrypted blob rejected on verify/restore.
    let blob_key = mneme_sync::blob_object_key(&vault.binary_digest);
    let saved_blob = {
        let mut guard = server.state.lock().unwrap();
        let entry = guard.objects.get_mut(&blob_key).expect("binary blob");
        let original = entry.clone();
        let last = entry.len() - 1;
        entry[last] ^= 0xff;
        original
    };
    let tampered_blob = run_cli_with_env(
        &[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    assert!(!tampered_blob.status.success());
    server
        .state
        .lock()
        .unwrap()
        .objects
        .insert(blob_key, saved_blob);

    // (e) Tampered manifest rejected on verify/restore.
    {
        let mut guard = server.state.lock().unwrap();
        let raw = guard
            .objects
            .get(&manifest_s1_key)
            .expect("manifest")
            .clone();
        let mut parsed: serde_json::Value = serde_json::from_slice(&raw).expect("json");
        parsed["issuedAtUnixSecs"] =
            serde_json::json!(parsed["issuedAtUnixSecs"].as_u64().unwrap() + 1);
        guard.objects.insert(
            manifest_s1_key.clone(),
            serde_json::to_vec(&parsed).unwrap(),
        );
    }
    let tampered_manifest = run_cli_with_env(
        &[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--manifest-key",
            &manifest_s1_key,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    assert!(!tampered_manifest.status.success());
}

#[test]
fn cli_remote_iroh_blobs_roundtrip_erasure_barrier_and_hydrate_s3_fallback() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    let iroh_dir = dir.path().join("iroh-remote");
    let enc_key_path = dir.path().join("enc.key");
    let vault = create_multi_blob_vault(&source);

    // 1. Push snapshot #1 to persistent `iroh-blobs` remote directory (`IrohBlobsRemote::with_persistent_dir`).
    let push_s1 = run_cli(&[
        "sync",
        "remote",
        "push",
        source.to_str().unwrap(),
        "--scope",
        "project:cedar",
        "--backend",
        "iroh-blobs",
        "--iroh-dir",
        iroh_dir.to_str().unwrap(),
    ]);
    let push_s1_json = parse_stdout_json(&push_s1);
    assert_eq!(push_s1_json["backend"], "iroh-blobs");
    assert_eq!(push_s1_json["alreadyPresent"], false);
    assert_eq!(push_s1_json["vaultId"], vault.vault_id);
    assert_no_sqlite_paths_in_dir(&iroh_dir);
    let signer_id = push_s1_json["signer"].as_str().unwrap().to_owned();
    let manifest_s1_key = push_s1_json["manifestKey"].as_str().unwrap().to_owned();
    let manifest_s1_digest = push_s1_json["manifestDigest"].as_str().unwrap().to_owned();
    assert!(iroh_dir.join(&manifest_s1_key).is_file());
    assert!(
        iroh_dir
            .join(mneme_sync::blob_object_key(&vault.binary_digest))
            .is_file()
    );

    // 1b. Native idempotent re-push across separate CLI invocation (reopening `with_persistent_dir`).
    let push_s1_dup = run_cli(&[
        "sync",
        "remote",
        "push",
        source.to_str().unwrap(),
        "--scope",
        "project:cedar",
        "--backend",
        "iroh-blobs",
        "--iroh-dir",
        iroh_dir.to_str().unwrap(),
    ]);
    let push_s1_dup_json = parse_stdout_json(&push_s1_dup);
    assert_eq!(push_s1_dup_json["backend"], "iroh-blobs");
    assert_eq!(push_s1_dup_json["alreadyPresent"], true);
    assert_eq!(push_s1_dup_json["manifestKey"], manifest_s1_key);
    assert_eq!(push_s1_dup_json["manifestDigest"], manifest_s1_digest);
    assert_eq!(push_s1_dup_json["blobsUploaded"], 0);
    assert!(push_s1_dup_json["blobsDeduplicated"].as_u64().unwrap() >= 5);

    // 2. Commit erasure barrier and push snapshot #2 to `iroh-blobs` remote.
    commit_erasure_barrier(&source, vault.sensitive_record_id, vault.sensitive_digest);
    let push_s2 = run_cli(&[
        "sync",
        "remote",
        "push",
        source.to_str().unwrap(),
        "--scope",
        "project:cedar",
        "--backend",
        "iroh-blobs",
        "--iroh-dir",
        iroh_dir.to_str().unwrap(),
    ]);
    let push_s2_json = parse_stdout_json(&push_s2);
    assert_eq!(push_s2_json["alreadyPresent"], false);
    assert_eq!(push_s2_json["eligibilityGeneration"], 2);
    assert!(push_s2_json["blobsDeduplicated"].as_u64().unwrap() >= 3);

    // 3. Restore historical snapshot #1 via `iroh-blobs` onto a fresh node; erasure barrier must hold.
    let restored_dir = dir.path().join("restored-iroh");
    let restore_out = run_cli(&[
        "sync",
        "remote",
        "restore",
        restored_dir.to_str().unwrap(),
        "--vault-id",
        &vault.vault_id,
        "--manifest-key",
        &manifest_s1_key,
        "--trusted-signer",
        &signer_id,
        "--backend",
        "iroh-blobs",
        "--iroh-dir",
        iroh_dir.to_str().unwrap(),
    ]);
    let restore_json = parse_stdout_json(&restore_out);
    assert_eq!(restore_json["backend"], "iroh-blobs");
    assert_eq!(restore_json["verifyHealthy"], true);
    assert_eq!(restore_json["manifestDigest"], manifest_s1_digest);
    assert_eq!(restore_json["suppressionLedgersScanned"], 2);
    assert!(
        restore_json["effectiveEligibilityGeneration"]
            .as_u64()
            .unwrap()
            >= 2
    );
    assert_eq!(
        mneme_store::payload::read(&restored_dir, vault.large_text_digest).expect("read large"),
        vault.large_text_bytes
    );
    assert!(mneme_store::payload::read(&restored_dir, vault.sensitive_digest).is_err());

    // 4. Tamper one persisted blob in `iroh-dir` -> `with_persistent_dir` reopen rejects fail-closed!
    let binary_rel_key = mneme_sync::blob_object_key(&vault.binary_digest);
    let binary_file = iroh_dir.join(&binary_rel_key);
    let original_binary = std::fs::read(&binary_file).expect("read persisted blob");
    let mut tampered = original_binary.clone();
    tampered[0] ^= 0xff;
    std::fs::write(&binary_file, &tampered).expect("write tampered blob");
    let failed_verify = run_cli(&[
        "sync",
        "remote",
        "verify",
        "--vault-id",
        &vault.vault_id,
        "--trusted-signer",
        &signer_id,
        "--backend",
        "iroh-blobs",
        "--iroh-dir",
        iroh_dir.to_str().unwrap(),
    ]);
    assert!(!failed_verify.status.success());

    // 4b. Hydrate without fallback must also fail closed on tampered `iroh-dir`.
    let failed_hydrate_path = dir.path().join("should-not-exist.bin");
    let digest_arg = format!("blake3:{}", vault.binary_digest.to_hex());
    let failed_hydrate = run_cli(&[
        "sync",
        "remote",
        "hydrate",
        "--vault-id",
        &vault.vault_id,
        "--digest",
        &digest_arg,
        "--out",
        failed_hydrate_path.to_str().unwrap(),
        "--backend",
        "iroh-blobs",
        "--iroh-dir",
        iroh_dir.to_str().unwrap(),
    ]);
    assert!(!failed_hydrate.status.success());
    assert!(!failed_hydrate_path.exists());

    // 4c. Symlinked blob file in `iroh-dir` must fail closed on `with_persistent_dir` reopen.
    #[cfg(unix)]
    {
        let symlink_target = dir.path().join("external-blob.bin");
        std::fs::write(&symlink_target, &original_binary).expect("write symlink target");
        std::fs::remove_file(&binary_file).expect("remove tampered blob");
        std::os::unix::fs::symlink(&symlink_target, &binary_file).expect("create symlink blob");
        let symlink_verify = run_cli(&[
            "sync",
            "remote",
            "verify",
            "--vault-id",
            &vault.vault_id,
            "--trusted-signer",
            &signer_id,
            "--backend",
            "iroh-blobs",
            "--iroh-dir",
            iroh_dir.to_str().unwrap(),
        ]);
        assert!(!symlink_verify.status.success());
        std::fs::remove_file(&binary_file).expect("remove symlink blob");
        std::fs::write(&binary_file, &tampered).expect("restore tampered blob");
    }

    // 5. Lazy `hydrate` with fallback: push encrypted copy to S3, keep primary `iroh-dir` tampered,
    //    and verify `mneme sync remote hydrate` transparently recovers from S3 fallback!
    let server = mock_s3::MockS3Server::start();
    let s3_envs = [
        ("MNEME_S3_ACCESS_KEY_ID", MOCK_S3_ACCESS_KEY),
        ("MNEME_S3_SECRET_ACCESS_KEY", MOCK_S3_SECRET_KEY),
    ];
    let keygen = run_cli(&[
        "sync",
        "remote",
        "keygen",
        "--out",
        enc_key_path.to_str().unwrap(),
    ]);
    assert!(keygen.status.success());
    let push_s3 = run_cli_with_env(
        &[
            "sync",
            "remote",
            "push",
            source.to_str().unwrap(),
            "--scope",
            "project:cedar",
            "--backend",
            "s3",
            "--s3-endpoint",
            &server.endpoint_url,
            "--s3-bucket",
            MOCK_S3_BUCKET,
            "--s3-region",
            MOCK_S3_REGION,
            "--s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    assert!(push_s3.status.success());

    let hydrated_out_path = dir.path().join("hydrated-binary.bin");
    let hydrate = run_cli_with_env(
        &[
            "sync",
            "remote",
            "hydrate",
            "--vault-id",
            &vault.vault_id,
            "--digest",
            &digest_arg,
            "--out",
            hydrated_out_path.to_str().unwrap(),
            "--backend",
            "iroh-blobs",
            "--iroh-dir",
            iroh_dir.to_str().unwrap(),
            "--fallback-s3-endpoint",
            &server.endpoint_url,
            "--fallback-s3-bucket",
            MOCK_S3_BUCKET,
            "--fallback-s3-region",
            MOCK_S3_REGION,
            "--fallback-s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let hydrate_json = parse_stdout_json(&hydrate);
    assert_eq!(hydrate_json["schema"], "mneme.sync.remote.hydrate.v1");
    assert_eq!(hydrate_json["source"], "fallback");
    assert_eq!(hydrate_json["bytes"], vault.binary_bytes.len());
    assert_eq!(
        std::fs::read(&hydrated_out_path).expect("read hydrated"),
        vault.binary_bytes
    );

    // 5b. Clean empty `iroh-dir` (cache miss) also hydrates transparently via `hydrate_blob_with_fallback`.
    let empty_iroh_dir = dir.path().join("empty-iroh-cache");
    let miss_hydrated_out_path = dir.path().join("hydrated-from-miss.bin");
    let hydrate_miss = run_cli_with_env(
        &[
            "sync",
            "remote",
            "hydrate",
            "--vault-id",
            &vault.vault_id,
            "--digest",
            &digest_arg,
            "--out",
            miss_hydrated_out_path.to_str().unwrap(),
            "--backend",
            "iroh-blobs",
            "--iroh-dir",
            empty_iroh_dir.to_str().unwrap(),
            "--fallback-s3-endpoint",
            &server.endpoint_url,
            "--fallback-s3-bucket",
            MOCK_S3_BUCKET,
            "--fallback-s3-region",
            MOCK_S3_REGION,
            "--fallback-s3-path-style",
            "--encryption-key-file",
            enc_key_path.to_str().unwrap(),
        ],
        &s3_envs,
    );
    let hydrate_miss_json = parse_stdout_json(&hydrate_miss);
    assert_eq!(hydrate_miss_json["source"], "fallback");
    assert_eq!(
        std::fs::read(&miss_hydrated_out_path).expect("read miss hydrated"),
        vault.binary_bytes
    );
}

#[test]
fn cli_remote_hydrate_from_live_allowlisted_iroh_peer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("peer-source");
    let client_state = dir.path().join("client-sync");
    let ready_file = dir.path().join("serve-ready.json");
    let vault = create_multi_blob_vault(&source);

    let id_a_json = parse_stdout_json(&run_cli(&["sync", "identity", source.to_str().unwrap()]));
    let node_a = id_a_json["nodeId"].as_str().unwrap().to_owned();
    let id_b_json = parse_stdout_json(&run_cli(&[
        "sync",
        "identity",
        dir.path().to_str().unwrap(),
        "--state-dir",
        client_state.to_str().unwrap(),
    ]));
    let node_b = id_b_json["nodeId"].as_str().unwrap().to_owned();

    // Mutual allowlist registration.
    assert!(
        run_cli(&[
            "sync",
            "peer",
            "allow",
            source.to_str().unwrap(),
            "--peer",
            &node_b,
            "--scope",
            "project:cedar",
        ])
        .status
        .success()
    );
    assert!(
        run_cli(&[
            "sync",
            "peer",
            "allow",
            dir.path().to_str().unwrap(),
            "--state-dir",
            client_state.to_str().unwrap(),
            "--peer",
            &node_a,
            "--scope",
            "project:cedar",
        ])
        .status
        .success()
    );

    // Start `mneme sync serve` on loopback.
    let mut server_child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            source.to_str().unwrap(),
            "--scope",
            "project:cedar",
            "--discovery",
            "offline",
            "--max-seconds",
            "30",
            "--ready-file",
            ready_file.to_str().unwrap(),
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sync serve");

    let mut ready_json: Option<serde_json::Value> = None;
    for _ in 0..READY_WAIT_POLLS {
        if let Ok(raw) = std::fs::read_to_string(&ready_file)
            && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            ready_json = Some(parsed);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(READY_POLL_MILLIS));
    }
    let ready = ready_json.expect("sync serve ready file");
    let peer_addr = ready["addrs"][0].as_str().expect("peer addr").to_owned();

    let hydrated_path = dir.path().join("hydrated-live-peer.bin");
    let digest_arg = format!("blake3:{}", vault.binary_digest.to_hex());
    let hydrate = run_cli(&[
        "sync",
        "remote",
        "hydrate",
        "--vault-id",
        &vault.vault_id,
        "--digest",
        &digest_arg,
        "--out",
        hydrated_path.to_str().unwrap(),
        "--backend",
        "iroh-blobs",
        "--peer",
        &node_a,
        "--peer-addr",
        &peer_addr,
        "--peer-state-dir",
        client_state.to_str().unwrap(),
    ]);

    let _killed = server_child.kill();
    let _waited = server_child.wait();

    let hydrate_json = parse_stdout_json(&hydrate);
    assert_eq!(hydrate_json["source"], "primary");
    assert_eq!(hydrate_json["bytes"], vault.binary_bytes.len());
    assert_eq!(
        std::fs::read(&hydrated_path).expect("read peer hydrated"),
        vault.binary_bytes
    );
}
