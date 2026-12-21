//! End-to-end offline CLI integration tests for `mneme ingest`.
#![allow(clippy::expect_used)] // fixtures fail at the assertion point, not a production path

use std::io::{Read, Write};

const ARXIV_ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
  <entry>
    <id>http://arxiv.org/abs/2611.18859v1</id>
    <published>2026-11-24T18:00:00Z</published>
    <title>Memo: Deterministic Memory &amp; Recall</title>
    <summary>We present Memo, a deterministic memory system.</summary>
    <author><name>Alice Quek</name></author>
    <author><name>Bob Smith</name></author>
    <link title="pdf" href="https://arxiv.org/pdf/2611.18859v1" rel="related" type="application/pdf"/>
  </entry>
</feed>"#;

const CROSSREF_JSON: &str = r#"{
  "status": "ok",
  "message": {
    "DOI": "10.1145/358916.361990",
    "title": ["<i>Mneme</i>: Durable External Memory"],
    "author": [
      { "given": "Jane", "family": "Doe" }
    ],
    "published-print": { "date-parts": [[2025, 6, 15]] },
    "abstract": "<jats:p>A system for durable memory.</jats:p>",
    "URL": "https://doi.org/10.1145/358916.361990"
  }
}"#;

fn spawn_mock_server() -> std::io::Result<(String, std::thread::JoinHandle<()>)> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let base_url = format!("http://{addr}");
    let handle = std::thread::spawn(move || serve_mock_requests(&listener));
    Ok((base_url, handle))
}

/// Serve fixture responses until a `/shutdown` request or a failed accept.
fn serve_mock_requests(listener: &std::net::TcpListener) {
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            break;
        };
        let Ok(path) = read_request_path(&mut stream) else {
            continue;
        };
        if path == "/shutdown" {
            write_best_effort(
                &mut stream,
                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
            );
            break;
        }
        write_fixture_response(&mut stream, &path);
    }
}

/// The request path from one complete request line.
fn read_request_path(stream: &mut std::net::TcpStream) -> std::io::Result<String> {
    let mut buf = [0_u8; 4096];
    let n = stream.read(&mut buf)?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let first_line = request.lines().next().unwrap_or("");
    Ok(first_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_owned())
}

/// One fixture response selected by request path.
fn fixture_response(path: &str) -> (&'static str, &'static str, &'static [u8]) {
    match path {
        "/api/query?id_list=2611.18859" => {
            ("200 OK", "application/atom+xml", ARXIV_ATOM.as_bytes())
        }
        "/works/10.1145%2F358916.361990" => {
            ("200 OK", "application/json", CROSSREF_JSON.as_bytes())
        }
        "/pdf/2611.18859.pdf" => ("200 OK", "application/pdf", b"%PDF-1.4\n%offline-fixture\n"),
        _ => (
            "500 Internal Server Error",
            "text/plain",
            b"mock server error",
        ),
    }
}

fn write_fixture_response(stream: &mut std::net::TcpStream, path: &str) {
    let (status, content_type, body) = fixture_response(path);
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    write_best_effort(stream, header.as_bytes());
    write_best_effort(stream, body);
}

/// Write one response fragment; a dropped client must not take the server down.
fn write_best_effort(stream: &mut std::net::TcpStream, bytes: &[u8]) {
    if stream.write_all(bytes).is_err() {
        // The client may have closed before reading the response.
    }
}

fn shutdown_mock_server(base_url: &str, handle: std::thread::JoinHandle<()>) {
    if let Some(host_port) = base_url.strip_prefix("http://")
        && let Ok(mut stream) = std::net::TcpStream::connect(host_port)
        && stream
            .write_all(b"GET /shutdown HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .is_err()
    {
        // The server may already have exited; cleanup is best-effort.
    }
    if handle.join().is_err() {
        // A panicking mock server thread is reported by the test body's assertions.
    }
}

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
}

#[test]
fn ingest_arxiv_and_doi_end_to_end_offline() -> std::io::Result<()> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_str = dir.path().to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str])?;
    assert!(
        init.status.success(),
        "workspace init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    let (base_url, server_handle) = spawn_mock_server()?;
    let arxiv_api = format!("{base_url}/api/query");
    let doi_api = format!("{base_url}/works");
    let pdf_base = format!("{base_url}/pdf");

    // 1. Ingest arXiv paper with --retain-pdf
    let first = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.18859",
        "--scope",
        "user:papers",
        "--retain-pdf",
        "--arxiv-api-base",
        &arxiv_api,
        "--arxiv-pdf-base",
        &pdf_base,
    ])?;
    assert!(
        first.status.success(),
        "first ingest failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_json: serde_json::Value =
        serde_json::from_slice(&first.stdout).expect("first ingest json");
    assert_eq!(first_json["committed"], true);
    assert_eq!(first_json["replayed"], false);
    assert_eq!(first_json["citekey"], "quek2026memo");
    assert!(first_json["pdf_source_id"].as_str().is_some());

    // 2. Re-ingest same arXiv ID -> idempotent replay
    let second = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.18859",
        "--scope",
        "user:papers",
        "--retain-pdf",
        "--arxiv-api-base",
        &arxiv_api,
        "--arxiv-pdf-base",
        &pdf_base,
    ])?;
    assert!(
        second.status.success(),
        "second ingest failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_json: serde_json::Value =
        serde_json::from_slice(&second.stdout).expect("second ingest json");
    assert_eq!(second_json["committed"], false);
    assert_eq!(second_json["replayed"], true);
    assert_eq!(second_json["entity_id"], first_json["entity_id"]);
    assert_eq!(second_json["document_id"], first_json["document_id"]);
    assert_eq!(second_json["pdf_source_id"], first_json["pdf_source_id"]);

    // 3. Dry-run DOI ingest -> does not commit
    let doi_dry = run_mneme(&[
        "ingest",
        root_str,
        "--doi",
        "10.1145/358916.361990",
        "--scope",
        "user:papers",
        "--dry-run",
        "--doi-api-base",
        &doi_api,
    ])?;
    assert!(
        doi_dry.status.success(),
        "doi dry-run failed: {}",
        String::from_utf8_lossy(&doi_dry.stderr)
    );
    let doi_dry_json: serde_json::Value =
        serde_json::from_slice(&doi_dry.stdout).expect("doi dry-run json");
    assert_eq!(doi_dry_json["committed"], false);
    assert_eq!(doi_dry_json["dry_run"], true);
    assert_eq!(doi_dry_json["citekey"], "doe2025mneme");

    // 4. Commit DOI ingest
    let doi_commit = run_mneme(&[
        "ingest",
        root_str,
        "--doi",
        "10.1145/358916.361990",
        "--scope",
        "user:papers",
        "--doi-api-base",
        &doi_api,
    ])?;
    assert!(
        doi_commit.status.success(),
        "doi commit failed: {}",
        String::from_utf8_lossy(&doi_commit.stderr)
    );
    let doi_commit_json: serde_json::Value =
        serde_json::from_slice(&doi_commit.stdout).expect("doi commit json");
    assert_eq!(doi_commit_json["committed"], true);
    assert_eq!(doi_commit_json["citekey"], "doe2025mneme");

    // 5. Fail-closed checks: malformed ID, HTTP 500, --convert without retained PDF
    let bad_id = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "not-an-arxiv-id",
        "--scope",
        "user:papers",
    ])?;
    assert!(!bad_id.status.success());

    let http_err = run_mneme(&[
        "ingest",
        root_str,
        "--arxiv",
        "2611.99999",
        "--scope",
        "user:papers",
        "--arxiv-api-base",
        &arxiv_api,
    ])?;
    assert!(!http_err.status.success());

    let convert_without_pdf = run_mneme(&[
        "ingest",
        root_str,
        "--doi",
        "10.1145/358916.361990",
        "--scope",
        "user:papers",
        "--doi-api-base",
        &doi_api,
        "--convert",
        "epub",
    ])?;
    assert!(!convert_without_pdf.status.success());

    shutdown_mock_server(&base_url, server_handle);
    Ok(())
}
