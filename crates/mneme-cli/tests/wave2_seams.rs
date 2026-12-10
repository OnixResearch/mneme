//! End-to-end integration tests for Wave 2 `wire-ingest-pages-and-code-seams`.
// Test-fixture helpers fail by panic at the assertion point, never in production code.
#![allow(
    unknown_lints,
    no_unwrap,
    no_expect,
    clippy::unwrap_used,
    clippy::expect_used
)]

use std::io::{BufRead, Read, Write};

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(mneme_bin())
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn run_mneme_stdin(args: &[&str], stdin_bytes: &[u8]) -> std::process::Output {
    let mut child = std::process::Command::new(mneme_bin())
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn mneme");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin_bytes)
        .expect("write stdin");
    child.wait_with_output().expect("wait mneme")
}

fn ws_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn append_pdf_literal(out: &mut String, text: &str) {
    out.push('(');
    let mut start = 0;
    for (index, escaped) in text.match_indices(['\\', '(', ')']) {
        out.push_str(&text[start..index]);
        out.push('\\');
        out.push_str(escaped);
        start = index.saturating_add(escaped.len());
    }
    out.push_str(&text[start..]);
    out.push(')');
}

fn fixture_content(lines: &[&str]) -> String {
    let mut stream = String::from("BT\n/F1 12 Tf\n72 720 Td\n");
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            stream.push_str("0 -18 Td\n");
        }
        append_pdf_literal(&mut stream, line);
        stream.push_str(" Tj\n");
    }
    stream.push_str("ET\n");
    stream
}

fn fixture_objects(title: Option<&str>, stream: &str) -> Vec<String> {
    let mut objects: Vec<String> = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_owned(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_owned(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n".to_owned(),
        "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_owned(),
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        ),
    ];
    if let Some(title) = title {
        let mut info = String::from("6 0 obj\n<< /Title ");
        append_pdf_literal(&mut info, title);
        info.push_str(" /Author (Alice Quek) >>\nendobj\n");
        objects.push(info);
    }
    assert_eq!(
        objects.len(),
        if title.is_some() { 6 } else { 5 },
        "fixture object table must match the cross-reference count"
    );
    assert!(
        objects.iter().all(|object| object.ends_with("endobj\n")),
        "every fixture object must terminate with endobj"
    );
    assert!(
        objects[4].starts_with(&format!("5 0 obj\n<< /Length {} >>", stream.len())),
        "content stream must declare its exact byte length"
    );
    objects
}

fn build_fixture_pdf(title: Option<&str>, lines: &[&str]) -> std::io::Result<Vec<u8>> {
    let objects = fixture_objects(title, &fixture_content(lines));
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    append_cross_reference(&mut pdf, &offsets, title)?;
    Ok(pdf)
}

fn append_cross_reference(
    pdf: &mut Vec<u8>,
    offsets: &[usize],
    title: Option<&str>,
) -> std::io::Result<()> {
    let xref_offset_bytes = pdf.len();
    // Include the free object at index zero in both xref and trailer counts.
    let object_count = offsets.len().saturating_add(1);
    write!(pdf, "xref\n0 {object_count}\n")?;
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset_bytes in offsets {
        writeln!(pdf, "{offset_bytes:010} 00000 n ")?;
    }
    let info_ref = if title.is_some() { " /Info 6 0 R" } else { "" };
    write!(
        pdf,
        "trailer\n<< /Size {object_count}{info_ref} /Root 1 0 R >>\nstartxref\n{xref_offset_bytes}\n%%EOF\n",
    )
}

const ARXIV_ATOM_ONE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
  <entry>
    <id>http://arxiv.org/abs/2611.18859v1</id>
    <published>2026-11-24T18:00:00Z</published>
    <title>Memo: Deterministic Memory &amp; Recall</title>
    <summary>We present Memo, a deterministic memory system.</summary>
    <author><name>Alice Quek</name></author>
    <link title="pdf" href="https://arxiv.org/pdf/2611.18859v1" rel="related" type="application/pdf"/>
  </entry>
</feed>"#;

const ARXIV_ATOM_TWO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
  <entry>
    <id>http://arxiv.org/abs/2611.19999v1</id>
    <published>2026-11-25T18:00:00Z</published>
    <title>Cedar: Re-Ingest PDF Provenance</title>
    <summary>Metadata-first ingestion upgraded later with retained PDF bytes.</summary>
    <author><name>Bob Chen</name></author>
    <link title="pdf" href="https://arxiv.org/pdf/2611.19999v1" rel="related" type="application/pdf"/>
  </entry>
</feed>"#;

fn spawn_pdf_server(
    pdf_bytes: std::sync::Arc<Vec<u8>>,
) -> std::io::Result<(String, std::thread::JoinHandle<()>)> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let base_url = format!("http://{addr}");
    let handle = std::thread::Builder::new().spawn(move || serve_pdf(&listener, &pdf_bytes))?;
    Ok((base_url, handle))
}

fn serve_pdf(listener: &std::net::TcpListener, pdf: &[u8]) {
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            break;
        };
        let mut buf = [0_u8; 4096];
        let message = stream.read(&mut buf);
        let Ok(n) = message else { continue };
        let request = String::from_utf8_lossy(&buf[..n]);
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1));
        // This fixture control connection is a one-way stop request.
        if path == Some("/shutdown") {
            break;
        }
        send_pdf_response(&mut stream, path, pdf);
    }
}

fn pdf_response<'a>(path: Option<&str>, pdf: &'a [u8]) -> (&'static str, &'static str, &'a [u8]) {
    match path {
        Some("/api/query?id_list=2611.18859") => {
            ("200 OK", "application/atom+xml", ARXIV_ATOM_ONE.as_bytes())
        }
        Some("/api/query?id_list=2611.19999") => {
            ("200 OK", "application/atom+xml", ARXIV_ATOM_TWO.as_bytes())
        }
        Some("/pdf/2611.18859.pdf" | "/pdf/2611.19999.pdf") => ("200 OK", "application/pdf", pdf),
        Some(_) | None => ("404 Not Found", "text/plain", b"not found"),
    }
}

fn send_pdf_response(stream: &mut std::net::TcpStream, path: Option<&str>, pdf: &[u8]) {
    let (status, content_type, body) = pdf_response(path, pdf);
    if let Err(error) = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .and_then(|()| stream.write_all(body))
        && !matches!(error.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset)
    {
        eprintln!("PDF fixture reply failed: {error}");
    }
}

fn shutdown_server(base_url: &str, handle: std::thread::JoinHandle<()>) -> std::io::Result<()> {
    let host_port = base_url.strip_prefix("http://").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid fixture URL")
    })?;
    let mut stream = std::net::TcpStream::connect(host_port)?;
    stream.write_all(b"GET /shutdown HTTP/1.1\r\nHost: localhost\r\n\r\n")?;
    drop(stream);
    handle
        .join()
        .map_err(|_| std::io::Error::other("PDF fixture listener panicked"))
}

#[test]
fn ingest_retain_pdf_convert_both_pages_original_verify_and_reingest_pdf_source()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str]);
    assert!(
        init.status.success(),
        "{}",
        String::from_utf8_lossy(&init.stderr)
    );

    let pdf_bytes = std::sync::Arc::new(build_fixture_pdf(
        Some("Memo: Deterministic Memory"),
        &[
            "1. Introduction",
            "Mneme ingests open-access PDFs and converts them cleanly.",
        ],
    )?);
    let (base_url, server_handle) = spawn_pdf_server(std::sync::Arc::clone(&pdf_bytes))?;
    let arxiv_api = format!("{base_url}/api/query");
    let pdf_base = format!("{base_url}/pdf");

    // 1. Ingest with --retain-pdf --convert both on offline fixture PDF.
    let out = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.18859",
        "--scope",
        "user:papers",
        "--retain-pdf",
        "--convert",
        "both",
        "--arxiv-api-base",
        &arxiv_api,
        "--arxiv-pdf-base",
        &pdf_base,
    ]);
    assert!(
        out.status.success(),
        "ingest --retain-pdf --convert both failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&out.stdout).expect("receipt json");
    let pdf_id = receipt["pdf_source_id"].as_str().expect("pdf_source_id");
    let pdf_rev = receipt["pdf_source_revision"]
        .as_str()
        .expect("pdf_source_revision");
    assert_eq!(receipt["converted"]["original-preserved"], true);
    assert!(receipt["converted"]["adoc"]["document"].as_str().is_some());
    assert!(receipt["converted"]["epub"]["source"].as_str().is_some());
    assert_eq!(
        receipt["converted"]["adoc"]["path"].as_str(),
        Some("derived/quek2026memo.adoc")
    );

    // Verify retained PDF has MediaExtent::Pages { page_count: 1 }.
    let ws = mneme_store::Workspace::open_read_only(&root, ws_config()).expect("ro open");
    let pdf_rec = ws
        .current_record(mneme_core::RecordId::from_hex(pdf_id).expect("pdf id"))
        .expect("read pdf rec")
        .expect("pdf rec exists");
    let parsed_source = mneme_memory::SourceView::parse(pdf_rec).expect("parse source");
    assert_eq!(
        parsed_source.media_extent,
        Some(mneme_core::MediaExtent::Pages { page_count: 1 })
    );
    drop(ws);

    // 2. Verify `mneme pages original` exports exact original PDF bytes.
    let exported_pdf = dir.path().join("exported.pdf");
    let capture_pin = format!("mneme-pages:{pdf_id}/{pdf_rev}");
    let pages_orig = run_mneme(&[
        "pages",
        "original",
        root_str,
        &capture_pin,
        exported_pdf.to_str().expect("utf8 out"),
        "--scope",
        "user:papers",
    ]);
    assert!(
        pages_orig.status.success(),
        "pages original failed: {}",
        String::from_utf8_lossy(&pages_orig.stderr)
    );
    assert_eq!(
        std::fs::read(&exported_pdf).expect("read exported"),
        pdf_bytes.as_slice()
    );

    // 3. Metadata-only ingest followed by re-ingest with --retain-pdf updates :pdf-source: deterministically.
    let meta_only = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.19999",
        "--scope",
        "user:papers",
        "--arxiv-api-base",
        &arxiv_api,
        "--arxiv-pdf-base",
        &pdf_base,
    ]);
    assert!(
        meta_only.status.success(),
        "meta-only ingest failed: {}",
        String::from_utf8_lossy(&meta_only.stderr)
    );
    let meta_json: serde_json::Value =
        serde_json::from_slice(&meta_only.stdout).expect("meta json");
    let adoc_path = root
        .join("working")
        .join(meta_json["document_path"].as_str().expect("doc path"));
    let before_adoc = std::fs::read_to_string(&adoc_path).expect("read before adoc");
    assert!(
        !before_adoc.contains(":pdf-source:"),
        "metadata-only ingest should not write :pdf-source:\n{before_adoc}"
    );

    let upgrade = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.19999",
        "--scope",
        "user:papers",
        "--retain-pdf",
        "--arxiv-api-base",
        &arxiv_api,
        "--arxiv-pdf-base",
        &pdf_base,
    ]);
    assert!(
        upgrade.status.success(),
        "upgrade --retain-pdf failed: {}",
        String::from_utf8_lossy(&upgrade.stderr)
    );
    let upgrade_json: serde_json::Value =
        serde_json::from_slice(&upgrade.stdout).expect("upgrade json");
    assert_eq!(upgrade_json["committed"], true);
    assert_eq!(upgrade_json["document_id"], meta_json["document_id"]);
    let expected_attr = format!(
        ":pdf-source: mneme-pages:{}/{}",
        upgrade_json["pdf_source_id"].as_str().expect("pdf id"),
        upgrade_json["pdf_source_revision"]
            .as_str()
            .expect("pdf rev")
    );
    let after_adoc = std::fs::read_to_string(&adoc_path).expect("read after adoc");
    assert!(
        after_adoc.contains(&expected_attr),
        "re-ingest --retain-pdf must update :pdf-source:\n{after_adoc}"
    );

    // Re-running --retain-pdf a third time replays idempotently.
    let replay = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.19999",
        "--scope",
        "user:papers",
        "--retain-pdf",
        "--arxiv-api-base",
        &arxiv_api,
        "--arxiv-pdf-base",
        &pdf_base,
    ]);
    assert!(replay.status.success());
    let replay_json: serde_json::Value =
        serde_json::from_slice(&replay.stdout).expect("replay json");
    assert_eq!(replay_json["replayed"], true);
    assert_eq!(replay_json["committed"], false);

    // 4. `mneme workspace verify` passes cleanly.
    let verify = run_mneme(&["workspace", "verify", root_str]);
    assert!(
        verify.status.success(),
        "workspace verify failed: {}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let verify_json: serde_json::Value =
        serde_json::from_slice(&verify.stdout).expect("verify json");
    assert_eq!(verify_json["healthy"], true);

    shutdown_server(&base_url, server_handle)?;
    Ok(())
}

fn git_cmd(repo: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_sample_git_repo(repo: &std::path::Path) {
    std::fs::create_dir_all(repo.join("src")).expect("mkdir src");
    git_cmd(repo, &["init", "-q"]);
    std::fs::write(
        repo.join("src/keep.rs"),
        "pub fn alpha_fn() -> i32 { 1 }\npub fn beta_fn() -> i32 { 2 }\n",
    )
    .expect("write keep.rs");
    std::fs::write(
        repo.join("src/remove.rs"),
        "pub fn gone_one() -> i32 { 10 }\npub fn gone_two() -> i32 { 20 }\n",
    )
    .expect("write remove.rs");
    git_cmd(repo, &["add", "."]);
    git_cmd(repo, &["commit", "-q", "-m", "initial"]);
}

#[test]
fn code_index_deletion_emits_matching_selectors_and_suppressions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let repo = dir.path().join("demo-repo");
    let vault_str = vault.to_str().expect("vault utf8");
    let repo_str = repo.to_str().expect("repo utf8");

    assert!(
        run_mneme(&["workspace", "init", vault_str])
            .status
            .success()
    );
    init_sample_git_repo(&repo);

    let first = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
    ]);
    assert!(
        first.status.success(),
        "first code index failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    // Delete src/remove.rs (file + source + 2 symbols + relations -> multiple tombstones).
    std::fs::remove_file(repo.join("src/remove.rs")).expect("remove file");
    git_cmd(&repo, &["add", "-A"]);
    git_cmd(&repo, &["commit", "-q", "-m", "delete remove.rs"]);

    let second = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
    ]);
    assert!(
        second.status.success(),
        "second code index failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_json: serde_json::Value =
        serde_json::from_slice(&second.stdout).expect("second json");
    let tombstoned = second_json["tombstonedRecords"]
        .as_u64()
        .expect("tombstoned");
    assert!(tombstoned >= 4, "expected >=4 tombstones, got {tombstoned}");

    let ws = mneme_store::Workspace::open_read_only(&vault, ws_config()).expect("ro open");
    let status = ws.status().expect("status");
    let op_id = format!("code-tombstone-demo-repo-seq{}", status.sequence);
    let selectors = ws.retention_selectors(&op_id).expect("selectors");
    let suppressions = ws.retention_suppressions(&op_id).expect("suppressions");
    assert_eq!(selectors.len(), suppressions.len());
    assert_eq!(selectors.len() as u64, tombstoned);
    for (idx, selector) in selectors.iter().enumerate() {
        assert_eq!(selector.ordinal, u32::try_from(idx).expect("ordinal"));
    }
}

#[test]
fn code_ingest_oracle_vein_stdin_auto_detect() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let vault_str = vault.to_str().expect("vault utf8");
    assert!(
        run_mneme(&["workspace", "init", vault_str])
            .status
            .success()
    );

    let vein_payload = serde_json::json!({
        "files_indexed": 2,
        "matches": [
            {
                "left": {
                    "repo": "alpha",
                    "path": "src/a.rs",
                    "symbol": "parse_packet",
                    "start_line": 10,
                    "end_line": 42,
                    "token_count": 120,
                    "blake3": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                },
                "right": {
                    "repo": "beta",
                    "path": "src/b.rs",
                    "symbol": "decode_packet",
                    "start_line": 5,
                    "end_line": 37,
                    "token_count": 118,
                    "blake3": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                },
                "jaccard": 0.91,
                "containment": 0.95,
                "shared_shingles": 44,
                "exact_ast_match": "near-clone"
            }
        ]
    });

    let out = run_mneme_stdin(
        &[
            "code",
            "ingest-oracle",
            vault_str,
            "-",
            "--scope",
            "project:code",
        ],
        serde_json::to_string(&vein_payload)
            .expect("json")
            .as_bytes(),
    );
    assert!(
        out.status.success(),
        "piped vein ingest-oracle failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("vein json");
    assert_eq!(json["committed"], true);
    assert_eq!(json["matchesRead"], 1);
    assert_eq!(json["proposedCloneRelations"], 1);
    assert_eq!(json["proposals"], 1);
}

#[test]
fn code_index_tombstones_removed_doc_symbol_refs_across_user_scopes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let repo = dir.path().join("demo-repo");
    let vault_str = vault.to_str().expect("vault utf8");
    let repo_str = repo.to_str().expect("repo utf8");

    assert!(
        run_mneme(&["workspace", "init", vault_str])
            .status
            .success()
    );
    init_sample_git_repo(&repo);

    // Import a user:notes document referencing both `alpha_fn` and `beta_fn`.
    let working = vault.join("working");
    std::fs::create_dir_all(&working).expect("mkdir working");
    let note_path = working.join("design-note.adoc");
    std::fs::write(
        &note_path,
        "= Design Note\n\nCalls `alpha_fn` and `beta_fn`.\n",
    )
    .expect("write note");
    let import1 = run_mneme(&[
        "document",
        "import",
        vault_str,
        "design-note.adoc",
        "--scope",
        "user:notes",
        "--actor",
        "tester",
        "--idempotency-key",
        "note-v1",
    ]);
    assert!(
        import1.status.success(),
        "doc import 1 failed: {}",
        String::from_utf8_lossy(&import1.stderr)
    );
    let import1_json: serde_json::Value =
        serde_json::from_slice(&import1.stdout).expect("import1 json");
    let doc_id = import1_json["documentId"].as_str().expect("doc id");

    // Index repo with --doc-scopes user:* so notes in user:notes are linked.
    let idx1 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--doc-scopes",
        "user:*",
    ]);
    assert!(
        idx1.status.success(),
        "code index 1 failed: {}",
        String::from_utf8_lossy(&idx1.stderr)
    );

    let ws1 = mneme_store::Workspace::open_read_only(&vault, ws_config()).expect("ro open 1");
    let refs1 = ws1
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code").expect("scope"),
            ),
            entity_type: Some("symbol_ref".to_owned()),
            ..Default::default()
        })
        .expect("query symbol_ref 1");
    let labels1: std::collections::BTreeSet<String> =
        refs1.items.into_iter().map(|e| e.label).collect();
    assert!(labels1.contains("alpha_fn"), "got {labels1:?}");
    assert!(labels1.contains("beta_fn"), "got {labels1:?}");
    drop(ws1);

    // Edit the user:notes document to remove `beta_fn`, re-import, and re-index.
    std::fs::write(&note_path, "= Design Note\n\nCalls only `alpha_fn`.\n").expect("update note");
    let import2 = run_mneme(&[
        "document",
        "import",
        vault_str,
        "design-note.adoc",
        "--document",
        doc_id,
        "--scope",
        "user:notes",
        "--actor",
        "tester",
        "--idempotency-key",
        "note-v2",
    ]);
    assert!(
        import2.status.success(),
        "doc import 2 failed: {}",
        String::from_utf8_lossy(&import2.stderr)
    );

    let idx2 = run_mneme(&[
        "code",
        "index",
        vault_str,
        repo_str,
        "--scope",
        "project:code",
        "--doc-scopes",
        "user:*",
    ]);
    assert!(
        idx2.status.success(),
        "code index 2 failed: {}",
        String::from_utf8_lossy(&idx2.stderr)
    );
    let idx2_json: serde_json::Value = serde_json::from_slice(&idx2.stdout).expect("idx2 json");
    assert_eq!(idx2_json["committed"], true);
    assert!(
        idx2_json["tombstonedRecords"].as_u64().expect("tomb") >= 2,
        "expected beta_fn symbol_ref + references_symbol tombstoned: {idx2_json}"
    );

    let ws2 = mneme_store::Workspace::open_read_only(&vault, ws_config()).expect("ro open 2");
    let refs2 = ws2
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code").expect("scope"),
            ),
            entity_type: Some("symbol_ref".to_owned()),
            ..Default::default()
        })
        .expect("query symbol_ref 2");
    let labels2: std::collections::BTreeSet<String> =
        refs2.items.into_iter().map(|e| e.label).collect();
    assert!(labels2.contains("alpha_fn"), "alpha_fn must stay live");
    assert!(!labels2.contains("beta_fn"), "beta_fn must be tombstoned");
    let rels2 = ws2
        .query_relations(&mneme_store::RelationQuery {
            scope: Some(
                mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "code").expect("scope"),
            ),
            relation_type: Some("references_symbol".to_owned()),
            ..Default::default()
        })
        .expect("query rels 2");
    assert_eq!(rels2.items.len(), 1, "only alpha_fn relation must remain");
}

#[cfg(unix)]
#[test]
fn read_only_vault_commands_and_mcp_repl_succeed_with_zero_writes() {
    use std::os::unix::fs::PermissionsExt;

    #[derive(Clone, Copy)]
    struct Modes {
        directory: u32,
        file: u32,
    }

    impl Modes {
        fn is_restoring(self) -> bool {
            self.directory & 0o200 != 0
        }

        fn apply_to_directory(self, path: &std::path::Path) -> std::io::Result<()> {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(self.directory))
        }
    }

    struct Directory {
        path: std::path::PathBuf,
        entries: std::fs::ReadDir,
    }

    fn visit(
        path: std::path::PathBuf,
        mode: Modes,
        ancestors: &mut Vec<Directory>,
    ) -> std::io::Result<()> {
        let metadata = std::fs::symlink_metadata(&path)?;
        if metadata.is_file() {
            return std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode.file));
        }
        if !metadata.is_dir() {
            return Err(std::io::Error::other(
                "unexpected file type in scratch vault",
            ));
        }
        if mode.is_restoring() {
            mode.apply_to_directory(&path)?;
        }
        let entries = std::fs::read_dir(&path)?;
        ancestors.reserve(1);
        ancestors.push(Directory { path, entries });
        Ok(())
    }

    fn set_tree_mode(path: &std::path::Path, mode: Modes) -> std::io::Result<()> {
        let mut ancestors = Vec::new();
        visit(path.to_path_buf(), mode, &mut ancestors)?;
        // Restore directories before descending; make them read-only after visiting children.
        while let Some(current) = ancestors.last_mut() {
            if let Some(entry) = current.entries.next() {
                visit(entry?.path(), mode, &mut ancestors)?;
            } else if let Some(done) = ancestors.pop()
                && !mode.is_restoring()
            {
                mode.apply_to_directory(&done.path)?;
            }
        }
        Ok(())
    }

    struct RestorePerms<'a>(&'a std::path::Path);
    impl Drop for RestorePerms<'_> {
        fn drop(&mut self) {
            if let Err(error) = set_tree_mode(
                self.0,
                Modes {
                    directory: 0o755,
                    file: 0o644,
                },
            ) {
                eprintln!("restore scratch vault permissions: {error}");
            }
        }
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("ro-vault");
    let vault_str = vault.to_str().expect("vault utf8");
    assert!(
        run_mneme(&["workspace", "init", vault_str])
            .status
            .success()
    );

    // Seed an entity and a document in user:notes, with NO sync/identity.key.
    let working = vault.join("working");
    std::fs::create_dir_all(&working).expect("mkdir working");
    std::fs::write(
        working.join("hello.adoc"),
        "= Hello Read Only\n\nStrictly read-only vault verification.\n",
    )
    .expect("write doc");
    let imp = run_mneme(&[
        "document",
        "import",
        vault_str,
        "hello.adoc",
        "--scope",
        "user:notes",
        "--actor",
        "tester",
        "--idempotency-key",
        "ro-doc-1",
    ]);
    assert!(
        imp.status.success(),
        "{}",
        String::from_utf8_lossy(&imp.stderr)
    );

    // Commit an entity too so `entity find` and MCP REPL see it.
    let mut ws = mneme_store::Workspace::open(&vault, ws_config()).expect("open rw");
    let base = ws.current_revision().expect("base");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "notes").expect("scope");
    let entity_id = mneme_core::RecordId::from_bytes([0x44; 16]);
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "tester".to_owned(),
        scope: scope.clone(),
        idempotency_key: "ro-entity-1".to_owned(),
        records: vec![mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: entity_id,
            revision_id: mneme_core::RevisionId::from_bytes([0x45; 16]),
            predecessor: None,
            scope,
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("note"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string("ReadOnlyTarget"),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        }],
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit entity");
    drop(ws);

    // Ensure sync/identity.key does NOT exist before freezing permissions.
    let identity_path = vault.join("sync").join("identity.key");
    assert!(!identity_path.exists());

    let session_path = dir.path().join("mcp-session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "principal": "ro-mcp-agent",
            "workspace_root": vault,
            "scopes": ["user:notes"]
        }))
        .expect("session json"),
    )
    .expect("write session");

    let _guard = RestorePerms(&vault);
    set_tree_mode(
        &vault,
        Modes {
            directory: 0o555,
            file: 0o444,
        },
    )
    .expect("make the scratch vault read-only");

    // 1. `mneme sync status` succeeds, reports `"identity": null`, and creates no identity.key.
    let sync_status = run_mneme(&["sync", "status", vault_str]);
    assert!(
        sync_status.status.success(),
        "sync status on read-only vault failed: {}",
        String::from_utf8_lossy(&sync_status.stderr)
    );
    let sync_json: serde_json::Value =
        serde_json::from_slice(&sync_status.stdout).expect("sync json");
    assert_eq!(sync_json["identity"], serde_json::Value::Null);
    assert_eq!(sync_json["nodeId"], serde_json::Value::Null);
    assert!(
        !identity_path.exists(),
        "sync status must not create identity.key"
    );

    // 2. `mneme entity find` succeeds on read-only vault.
    let entity_find = run_mneme(&["entity", "find", vault_str, "--scope", "user:notes"]);
    assert!(
        entity_find.status.success(),
        "entity find on read-only vault failed: {}",
        String::from_utf8_lossy(&entity_find.stderr)
    );
    let ent_json: serde_json::Value =
        serde_json::from_slice(&entity_find.stdout).expect("entity json");
    assert!(
        ent_json["entities"]
            .as_array()
            .expect("entities")
            .iter()
            .any(|e| e["label"] == "ReadOnlyTarget")
    );

    // 3. `mneme document list` succeeds on read-only vault.
    let doc_list = run_mneme(&["document", "list", vault_str, "--scope", "user:notes"]);
    assert!(
        doc_list.status.success(),
        "document list on read-only vault failed: {}",
        String::from_utf8_lossy(&doc_list.stderr)
    );
    let doc_json: serde_json::Value = serde_json::from_slice(&doc_list.stdout).expect("doc json");
    assert_eq!(doc_json["documents"].as_array().expect("docs").len(), 1);

    // 4. `mneme workspace status` & `mneme memory workspace-query` succeed on read-only vault.
    let ws_status = run_mneme(&["workspace", "status", vault_str]);
    assert!(
        ws_status.status.success(),
        "workspace status failed: {}",
        String::from_utf8_lossy(&ws_status.stderr)
    );
    let gw_query = run_mneme(&[
        "memory",
        "workspace-query",
        vault_str,
        "--query",
        "ReadOnlyTarget",
        "--scope",
        "user:notes",
    ]);
    assert!(
        gw_query.status.success(),
        "workspace-query failed: {}",
        String::from_utf8_lossy(&gw_query.stderr)
    );

    // 5. MCP Datalog REPL (`open` + `query_relation` + `close`) succeeds on read-only vault.
    let mut mcp_child = std::process::Command::new(mneme_bin())
        .args(["agent", "mcp", "--full-catalog", "--session"])
        .arg(&session_path)
        .env_remove("MNEME_MCP_CODE_MODE")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn mcp");
    let mut mcp_in = mcp_child.stdin.take().expect("mcp stdin");
    let mut mcp_out = std::io::BufReader::new(mcp_child.stdout.take().expect("mcp stdout"));

    let mut rpc = |id: u64, method: &str, params: serde_json::Value| -> serde_json::Value {
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        writeln!(mcp_in, "{req}").expect("write mcp req");
        mcp_in.flush().expect("flush mcp req");
        let mut line = String::new();
        mcp_out.read_line(&mut line).expect("read mcp resp");
        serde_json::from_str(&line).expect("parse mcp resp")
    };

    let init_resp = rpc(1, "initialize", serde_json::json!({}));
    assert!(init_resp.get("result").is_some(), "{init_resp}");

    let open_resp = rpc(
        2,
        "tools/call",
        serde_json::json!({
            "name": "mneme_datalog_repl",
            "arguments": {
                "contract_version": 1,
                "request_id": "ro-open-1",
                "scope": "user:notes",
                "action": "open"
            }
        }),
    );
    assert_eq!(open_resp["result"]["isError"], false, "{open_resp}");
    let open_text = open_resp["result"]["content"][0]["text"]
        .as_str()
        .expect("open text");
    let open_json: serde_json::Value = serde_json::from_str(open_text).expect("open json");
    let session_id = open_json["sessionId"].as_str().expect("sessionId");

    let query_resp = rpc(
        3,
        "tools/call",
        serde_json::json!({
            "name": "mneme_datalog_repl",
            "arguments": {
                "contract_version": 1,
                "request_id": "ro-query-1",
                "scope": "user:notes",
                "action": "query_relation",
                "session_id": session_id,
                "relation": "entity"
            }
        }),
    );
    assert_eq!(query_resp["result"]["isError"], false, "{query_resp}");

    let close_resp = rpc(
        4,
        "tools/call",
        serde_json::json!({
            "name": "mneme_datalog_repl",
            "arguments": {
                "contract_version": 1,
                "request_id": "ro-close-1",
                "scope": "user:notes",
                "action": "close",
                "session_id": session_id
            }
        }),
    );
    assert_eq!(close_resp["result"]["isError"], false, "{close_resp}");
    drop(mcp_in);
    let mcp_status = mcp_child.wait().expect("wait mcp");
    assert!(mcp_status.success());
}

#[cfg(unix)]
#[test]
fn minercmd_verifies_verbatim_span_against_committed_framed_blob() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path().join("vault");
    let vault_str = vault.to_str().expect("vault utf8");
    let mut ws = mneme_store::Workspace::create(&vault, ws_config()).expect("create ws");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    // Commit a >8 KiB compressible source blob so the store stores it Zstd-framed (`MNZSTD01`).
    let prefix = "Repeated compressible header lines for Zstd framing check.\n".repeat(160);
    let quote = "EXACT_MINER_VERBATIM_FRAMED_QUOTE";
    let suffix = "\nRepeated compressible footer lines for Zstd framing check.".repeat(40);
    let full_text = format!("{prefix}{quote}{suffix}");
    let start = u64::try_from(prefix.len()).expect("start");
    let end_inclusive = start + u64::try_from(quote.len()).expect("len") - 1;

    let src_id = mneme_core::RecordId::from_bytes([0x81; 16]);
    let ent_id = mneme_core::RecordId::from_bytes([0x82; 16]);
    let (src_draft, src_blob) = mneme_memory::build_source(
        src_id,
        mneme_core::RevisionId::from_bytes([0x83; 16]),
        &scope,
        mneme_memory::SourceOptions {
            bytes: full_text.as_bytes(),
            media_type: "text/plain",
            entity: Some(ent_id),
            path_hint: Some("framed-source.txt"),
        },
    )
    .expect("build source");
    let base = ws.current_revision().expect("base");
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "seed".to_owned(),
        scope: scope.clone(),
        idempotency_key: "seed-framed-miner".to_owned(),
        records: vec![
            mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: ent_id,
                revision_id: mneme_core::RevisionId::from_bytes([0x84; 16]),
                predecessor: None,
                scope: scope.clone(),
                payload: mneme_core::Payload::new([
                    (
                        mneme_core::Symbol::from("entity-type"),
                        mneme_core::Value::symbol("note"),
                    ),
                    (
                        mneme_core::Symbol::from("label"),
                        mneme_core::Value::string("Framed Target"),
                    ),
                    (
                        mneme_core::Symbol::from("properties"),
                        mneme_core::Value::dictionary([]),
                    ),
                ]),
            },
            src_draft,
        ],
        source_blobs: vec![src_blob],
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .expect("commit framed source");
    drop(ws);

    let miner_script = dir.path().join("mock-miner.sh");
    std::fs::write(
        &miner_script,
        "#!/bin/sh\nset -eu\nreq=$(cat)\nbase=$(printf '%s' \"$req\" | sed -n 's/.*\"baseRevision\":\"\\([^\"]*\\)\".*/\\1/p')\nsed \"s/__BASE__/$base/g\" \"$1\"\n",
    )
    .expect("write miner script");
    std::fs::set_permissions(&miner_script, std::fs::Permissions::from_mode(0o755))
        .expect("chmod miner");

    let build_proposal = |path: &std::path::Path, q: &str, id_byte: u8| {
        let ts = mneme_core::RecordedTime::new(
            mneme_core::Timestamp::parse("2026-11-26T00:00:00Z").expect("ts"),
            1,
        );
        let assertion_id = mneme_core::RecordId::from_bytes([id_byte; 16]);
        let evidence_id = mneme_core::RecordId::from_bytes([id_byte.wrapping_add(1); 16]);
        let assertion = mneme_core::RecordEnvelope {
            schema_version: 5,
            kind: mneme_core::RecordKind::Assertion,
            record_id: assertion_id,
            revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(2); 16]),
            predecessor: None,
            scope: scope.clone(),
            recorded: ts,
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("subject"),
                    mneme_core::Reference::local(ent_id, mneme_core::RecordKind::Entity).to_value(),
                ),
                (
                    mneme_core::Symbol::from("predicate"),
                    mneme_core::Value::symbol("claims"),
                ),
                (
                    mneme_core::Symbol::from("value"),
                    mneme_core::Value::string("verified from framed blob"),
                ),
                (
                    mneme_core::Symbol::from("stance"),
                    mneme_core::Value::symbol("affirm"),
                ),
                (
                    mneme_core::Symbol::from("lifecycle"),
                    mneme_core::Value::symbol("proposed"),
                ),
                (
                    mneme_core::Symbol::from("origin"),
                    mneme_core::Value::symbol("model-extraction"),
                ),
                (
                    mneme_core::Symbol::from("asserted-by"),
                    mneme_core::Value::string("framed-span-miner"),
                ),
                (
                    mneme_core::Symbol::from("valid-time"),
                    mneme_core::ValidTime::Unknown.to_value(),
                ),
                (
                    mneme_core::Symbol::from("evidence"),
                    mneme_core::Value::set([mneme_core::Reference::local(
                        evidence_id,
                        mneme_core::RecordKind::Evidence,
                    )
                    .to_value()]),
                ),
            ]),
        };
        let evidence = mneme_core::RecordEnvelope {
            schema_version: 5,
            kind: mneme_core::RecordKind::Evidence,
            record_id: evidence_id,
            revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(3); 16]),
            predecessor: None,
            scope: scope.clone(),
            recorded: ts,
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("assertion"),
                    mneme_core::Reference::local(assertion_id, mneme_core::RecordKind::Assertion)
                        .to_value(),
                ),
                (
                    mneme_core::Symbol::from("source"),
                    mneme_core::Reference::local(src_id, mneme_core::RecordKind::SourceRevision)
                        .to_value(),
                ),
                (
                    mneme_core::Symbol::from("span"),
                    mneme_core::SourceSpan::new(start, end_inclusive)
                        .expect("span")
                        .to_value(),
                ),
                (
                    mneme_core::Symbol::from("relation"),
                    mneme_core::Value::symbol("supports"),
                ),
                (
                    mneme_core::Symbol::from("origin"),
                    mneme_core::Value::symbol("model-extraction"),
                ),
                (
                    mneme_core::Symbol::from("ancestry"),
                    mneme_core::Value::set([mneme_core::Reference::local(
                        src_id,
                        mneme_core::RecordKind::SourceRevision,
                    )
                    .to_value()]),
                ),
                (
                    mneme_core::Symbol::from("quote"),
                    mneme_core::Value::string(q),
                ),
            ]),
        };
        let proposal = serde_json::json!({
            "format": "mneme.miner-proposal",
            "version": 1,
            "minerId": "framed-span-miner",
            "minerVersion": "0.1.0",
            "baseRevision": "__BASE__",
            "newCursor": format!("cursor-{id_byte}"),
            "records": [
                mneme_core::encode_value(&assertion.to_value()),
                mneme_core::encode_value(&evidence.to_value())
            ],
            "sourceBlobs": [],
            "diagnostics": []
        });
        std::fs::write(path, serde_json::to_string(&proposal).expect("json")).expect("write");
    };

    // 1. Matching verbatim quote against Zstd-framed committed blob succeeds.
    let ok_proposal = dir.path().join("ok.json");
    build_proposal(&ok_proposal, quote, 0x90);
    let ok_run = run_mneme(&[
        "miner",
        "run",
        vault_str,
        "--scope",
        "project:cedar",
        "--exec",
        miner_script.to_str().expect("script"),
        "--",
        ok_proposal.to_str().expect("ok"),
    ]);
    assert!(
        ok_run.status.success(),
        "miner verbatim span on framed blob failed: {}",
        String::from_utf8_lossy(&ok_run.stderr)
    );

    // 2. Tampered quote fails closed.
    let bad_proposal = dir.path().join("bad.json");
    build_proposal(&bad_proposal, "WRONG_MINER_VERBATIM_FRAMED_QUOTE", 0xa0);
    let bad_run = run_mneme(&[
        "miner",
        "run",
        vault_str,
        "--scope",
        "project:cedar",
        "--exec",
        miner_script.to_str().expect("script"),
        "--",
        bad_proposal.to_str().expect("bad"),
    ]);
    assert!(
        !bad_run.status.success(),
        "tampered verbatim quote must fail closed"
    );
}
