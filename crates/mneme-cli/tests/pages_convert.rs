//! Integration tests for `mneme pages convert` (#88).
#![allow(
    unknown_lints,
    no_unwrap,
    no_expect,
    clippy::unwrap_used,
    clippy::expect_used
)] // fixtures fail at the assertion point, not a production path

fn scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
}

fn mneme_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mneme")
}

fn run_cli(args: &[&str]) -> std::process::Output {
    std::process::Command::new(mneme_bin())
        .args(args)
        .output()
        .expect("run mneme cli")
}

/// The fixed catalog, pages, page, and font objects of the fixture PDF.
const FIXED_PDF_OBJECTS: [&str; 4] = [
    "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
    "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
    "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n",
    "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
];

/// Build a minimal, valid born-digital PDF 1.4 with optional `/Title` metadata and text lines.
fn build_fixture_pdf(title: Option<&str>, lines: &[&str]) -> Vec<u8> {
    let stream = pdf_content_stream(lines);
    let objects = pdf_objects(title, &stream);
    assemble_pdf(&objects, title.is_some())
}

/// Escape PDF string-literal delimiters in fixture text.
fn pdf_literal_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// The text-showing content stream for one page.
fn pdf_content_stream(lines: &[&str]) -> String {
    let mut stream = String::from("BT\n/F1 12 Tf\n72 720 Td\n");
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            stream.push_str("0 -18 Td\n");
        }
        let escaped = pdf_literal_text(line);
        stream.push_str(&format!("({escaped}) Tj\n"));
    }
    stream.push_str("ET\n");
    stream
}

/// The numbered indirect objects, including optional document information.
fn pdf_objects(title: Option<&str>, stream: &str) -> Vec<String> {
    let mut objects: Vec<String> = FIXED_PDF_OBJECTS
        .iter()
        .map(|object| (*object).to_owned())
        .collect();
    objects.push(format!(
        "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
        stream.len(),
        stream
    ));
    if let Some(title) = title {
        objects.push(format!(
            "6 0 obj\n<< /Title ({}) /Author (Fixture Author) >>\nendobj\n",
            pdf_literal_text(title)
        ));
    }
    objects
}

/// Write the PDF header, objects, cross-reference table, and trailer.
fn assemble_pdf(objects: &[String], has_title: bool) -> Vec<u8> {
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for obj in objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    for (index, offset) in offsets.iter().enumerate() {
        assert!(
            pdf[*offset..].starts_with(format!("{} 0 obj", index.saturating_add(1)).as_bytes()),
            "object {index} must start at the offset recorded for it"
        );
    }
    let xref_offset_bytes = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len().saturating_add(1)).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    let info_ref = if has_title { " /Info 6 0 R" } else { "" };
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {}{info_ref} /Root 1 0 R >>\nstartxref\n{xref_offset_bytes}\n%%EOF\n",
            objects.len().saturating_add(1)
        )
        .as_bytes(),
    );
    assert!(
        pdf[xref_offset_bytes..].starts_with(b"xref"),
        "startxref must address the cross-reference table"
    );
    pdf
}

fn commit_pdf_original(
    root: &std::path::Path,
    pdf_bytes: &[u8],
    id_byte: u8,
) -> mneme_core::SourcePin {
    let mut workspace = fixture_workspace(root);
    let pin = fixture_pin(id_byte);
    commit_captured_pdf(&mut workspace, pin, pdf_bytes, id_byte);
    pin
}

/// An empty workspace with a fixed clock and no injected faults.
fn fixture_workspace(root: &std::path::Path) -> mneme_store::Workspace {
    mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("create workspace")
}

/// The source pin this fixture commits its PDF bytes under.
fn fixture_pin(id_byte: u8) -> mneme_core::SourcePin {
    mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([id_byte; 16]),
        mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(1); 16]),
    )
}

/// Commit one captured PDF original and prove the commit advanced the workspace.
fn commit_captured_pdf(
    workspace: &mut mneme_store::Workspace,
    pin: mneme_core::SourcePin,
    pdf_bytes: &[u8],
    id_byte: u8,
) {
    let (record, blob) = mneme_memory::build_captured_source(
        pin.source(),
        pin.revision(),
        &scope(),
        mneme_memory::SourceOptions {
            bytes: pdf_bytes,
            media_type: "application/pdf",
            entity: None,
            path_hint: Some("fixture.pdf"),
        },
        mneme_core::MediaExtent::Pages { page_count: 1 },
    )
    .expect("build pdf source");
    let base = workspace.current_revision().expect("base");
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "test".to_owned(),
            scope: scope(),
            idempotency_key: format!("pdf-original-{id_byte}"),
            records: vec![record],
            source_blobs: vec![blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit pdf");
    assert_ne!(
        outcome.revision, base,
        "a fixture commit must advance past its base revision"
    );
    assert_eq!(
        workspace.current_revision().expect("committed current"),
        outcome.revision,
        "the workspace must publish the revision a fixture commit reports"
    );
}

#[test]
fn born_digital_pdf_converts_to_derived_adoc_and_epub3_preserving_original_and_recall() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("ws");
    let out_dir = temp.path().join("out");
    let pdf_bytes = build_fixture_pdf(
        Some("Fixture Paper Title"),
        &[
            "TECHNICAL REPORT",
            "1. Introduction",
            "Mneme preserves immutable originals and converts PDFs deterministically.",
        ],
    );
    let pdf_pin = commit_pdf_original(&root, &pdf_bytes, 0xa1);
    let source_arg = format!(
        "{}/{}",
        pdf_pin.source().to_hex(),
        pdf_pin.revision().to_hex()
    );

    let output = run_cli(&[
        "pages",
        "convert",
        root.to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--source",
        &source_arg,
        "--format",
        "both",
        "--backend",
        "pdftotext",
        "--out",
        out_dir.to_str().expect("out"),
    ]);
    assert!(
        output.status.success(),
        "convert failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(json["backend"], "pdftotext");
    assert_eq!(json["title"], "Fixture Paper Title");
    assert_eq!(json["original-preserved"], true);

    let adoc_out =
        std::path::PathBuf::from(json["adoc"]["out-path"].as_str().expect("adoc out-path"));
    let adoc_text = std::fs::read_to_string(&adoc_out).expect("read adoc");
    assert!(adoc_text.contains("= Fixture Paper Title"));
    assert!(adoc_text.contains(":conversion_backend: pdftotext"));
    assert!(adoc_text.contains(":source_pdf_digest:"));
    assert!(adoc_text.contains("Mneme preserves immutable originals"));

    let epub_out =
        std::path::PathBuf::from(json["epub"]["out-path"].as_str().expect("epub out-path"));
    let epub_bytes = std::fs::read(&epub_out).expect("read epub");
    assert_eq!(&epub_bytes[0..4], b"PK\x03\x04");

    // Verify derived provenance on the committed SourceRevision
    let derived_source_str = json["adoc"]["source"].as_str().expect("adoc source");
    let (ds_id, ds_rev) = derived_source_str.split_once('/').expect("pin");
    let ds_id = mneme_core::RecordId::from_hex(ds_id).expect("id");
    let ds_rev = mneme_core::RevisionId::from_hex(ds_rev).expect("rev");

    let mut workspace = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(2_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .expect("reopen");
    let view = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .view()
        .expect("view");
    let source = view.source_at(ds_id, ds_rev).expect("derived source");
    assert_eq!(source.acquisition, mneme_core::Acquisition::Derived);
    assert_eq!(source.derived_from, Some(pdf_pin));
    let derivation = source.derivation.expect("derivation");
    assert_eq!(derivation.source(), pdf_pin);
    assert_eq!(derivation.backend().as_str(), "pdftotext");

    // Verify mneme-recall indexes and retrieves passages from the derived .adoc with byte spans
    let revision = workspace.current_revision().expect("current revision");
    let mut recall = mneme_recall::Service::new(&mut workspace);
    let mut recall_req = mneme_recall::Request::lexical(
        "test",
        scope(),
        revision,
        mneme_core::Timestamp::from_nanos(2_000),
        "immutable originals",
    );
    recall_req.access = mneme_memory::Access::Operator;
    let recalled = recall.recall(recall_req).expect("recall");
    let hit = recalled
        .candidates
        .iter()
        .find(|candidate| candidate.text.contains("immutable originals"))
        .expect("derived adoc should be searchable in mneme-recall");
    assert_eq!(hit.source, Some(ds_id));
    assert_eq!(hit.source_revision, Some(ds_rev));
    assert!(
        hit.span.is_some(),
        "recall hit must carry byte-span citation"
    );

    // Verify original PDF roundtrips bit-for-bit
    let exported_pdf = temp.path().join("roundtrip.pdf");
    let orig = run_cli(&[
        "pages",
        "original",
        root.to_str().expect("root"),
        &source_arg,
        exported_pdf.to_str().expect("roundtrip"),
        "--scope",
        "project:cedar",
    ]);
    assert!(
        orig.status.success(),
        "{}",
        String::from_utf8_lossy(&orig.stderr)
    );
    assert_eq!(
        std::fs::read(&exported_pdf).expect("roundtrip bytes"),
        pdf_bytes
    );

    // Verify idempotent replay
    let out_dir_2 = temp.path().join("out2");
    let replay = run_cli(&[
        "pages",
        "convert",
        root.to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--source",
        &source_arg,
        "--format",
        "both",
        "--backend",
        "pdftotext",
        "--out",
        out_dir_2.to_str().expect("out2"),
    ]);
    assert!(replay.status.success());
    let json2: serde_json::Value = serde_json::from_slice(&replay.stdout).expect("json2");
    assert_eq!(json2["adoc"]["document"], json["adoc"]["document"]);
    assert_eq!(json2["adoc"]["source"], json["adoc"]["source"]);
    let epub_bytes_2 = std::fs::read(json2["epub"]["out-path"].as_str().expect("epub2 out-path"))
        .expect("read epub2");
    assert_eq!(epub_bytes, epub_bytes_2, "EPUB 3 replay must be identical");
}

#[test]
fn empty_scanned_pdf_fails_closed_with_ocr_diagnostic() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("ws");
    let pdf_bytes = build_fixture_pdf(Some("Scanned Page"), &[]);
    let pdf_pin = commit_pdf_original(&root, &pdf_bytes, 0xb1);
    let source_arg = format!(
        "{}/{}",
        pdf_pin.source().to_hex(),
        pdf_pin.revision().to_hex()
    );

    let output = run_cli(&[
        "pages",
        "convert",
        root.to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--source",
        &source_arg,
        "--backend",
        "auto",
    ]);
    assert!(
        !output.status.success(),
        "empty/scanned PDF must fail closed"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("empty or scanned PDF"),
        "expected scanned PDF diagnostic, got: {stderr}"
    );
    assert!(
        stderr.contains("ocria-nano"),
        "expected OCR diagnostic, got: {stderr}"
    );
}

#[test]
fn arxiv_html_requires_allow_network() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("ws");
    let pdf_bytes = build_fixture_pdf(Some("Test"), &["Hello world"]);
    let pdf_pin = commit_pdf_original(&root, &pdf_bytes, 0xc1);
    let source_arg = format!(
        "{}/{}",
        pdf_pin.source().to_hex(),
        pdf_pin.revision().to_hex()
    );

    let output = run_cli(&[
        "pages",
        "convert",
        root.to_str().expect("root"),
        "--scope",
        "project:cedar",
        "--source",
        &source_arg,
        "--backend",
        "arxiv-html",
        "--source-url",
        "https://arxiv.org/abs/2610.02202",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--allow-network"), "stderr: {stderr}");
}
