//! Integration tests for Source-First Office Open XML import (`#76`):
//! `.docx`, `.pptx`, and `.xlsx` via `mneme document import`.

use std::io::Write;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const SCOPE: &str = "project:cedar";
const ACTOR: &str = "office-import-test";

#[derive(Clone, Copy)]
enum CompressionMode {
    Stored,
    Deflate,
}

#[derive(Clone, Copy)]
struct ZipEntrySpec<'a> {
    name: &'a str,
    data: &'a [u8],
    mode: CompressionMode,
    flags: u16,
    override_method: Option<u16>,
    override_crc: Option<u32>,
    override_uncompressed: Option<u32>,
}

impl<'a> ZipEntrySpec<'a> {
    fn stored(name: &'a str, data: &'a [u8]) -> Self {
        Self {
            name,
            data,
            mode: CompressionMode::Stored,
            flags: 0x0800,
            override_method: None,
            override_crc: None,
            override_uncompressed: None,
        }
    }

    fn deflated(name: &'a str, data: &'a [u8]) -> Self {
        Self {
            name,
            data,
            mode: CompressionMode::Deflate,
            flags: 0x0800,
            override_method: None,
            override_crc: None,
            override_uncompressed: None,
        }
    }
}

fn build_zip(entries: &[ZipEntrySpec<'_>]) -> TestResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for entry in entries {
        let local_offset = u32::try_from(out.len())?;
        let (default_method, payload) = match entry.mode {
            CompressionMode::Stored => (0_u16, entry.data.to_vec()),
            CompressionMode::Deflate => {
                let mut encoder =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(entry.data)?;
                (8_u16, encoder.finish()?)
            }
        };
        let method = entry.override_method.unwrap_or(default_method);
        let mut crc = flate2::Crc::new();
        crc.update(entry.data);
        let crc_val = entry.override_crc.unwrap_or(crc.sum());
        let name_bytes = entry.name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())?;
        let comp_len = u32::try_from(payload.len())?;
        let uncomp_len = match entry.override_uncompressed {
            Some(value) => value,
            None => u32::try_from(entry.data.len())?,
        };

        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&entry.flags.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0x0021_u16.to_le_bytes());
        out.extend_from_slice(&crc_val.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        cd.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&entry.flags.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0x0021_u16.to_le_bytes());
        cd.extend_from_slice(&crc_val.to_le_bytes());
        cd.extend_from_slice(&comp_len.to_le_bytes());
        cd.extend_from_slice(&uncomp_len.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0_u64.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&local_offset.to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len())?;
    let cd_size = u32::try_from(cd.len())?;
    let count = u16::try_from(entries.len())?;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    Ok(out)
}

fn run_mneme(args: &[&str]) -> TestResult<std::process::Output> {
    Ok(std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()?)
}

fn init_workspace(root: &std::path::Path) -> TestResult {
    let root_str = root.to_str().ok_or("utf8 root")?;
    let output = run_mneme(&["workspace", "init", root_str])?;
    assert!(
        output.status.success(),
        "workspace init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn scope_id() -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        "cedar",
    )?)
}

fn verify_retained_original_and_provenance(
    root: &std::path::Path,
    import_json: &serde_json::Value,
    expected_bytes: &[u8],
    expected_media_type: &str,
) -> TestResult<(mneme_core::RecordId, mneme_core::RevisionId)> {
    let orig_src = mneme_core::RecordId::from_hex(
        import_json["originalSource"]
            .as_str()
            .ok_or("originalSource")?,
    )?;
    let orig_rev = mneme_core::RevisionId::from_hex(
        import_json["originalSourceRevision"]
            .as_str()
            .ok_or("originalSourceRevision")?,
    )?;
    let derived_src =
        mneme_core::RecordId::from_hex(import_json["source"].as_str().ok_or("source")?)?;
    let derived_rev = mneme_core::RevisionId::from_hex(
        import_json["sourceRevision"]
            .as_str()
            .ok_or("sourceRevision")?,
    )?;

    let mut ws = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())?;
    let view = mneme_memory::Engine::new(&mut ws, mneme_memory::Access::Operator).view()?;

    let original = view.source_at(orig_src, orig_rev)?;
    assert_eq!(original.acquisition, mneme_core::Acquisition::Imported);
    let mneme_core::SourceContent::Retained(retained) = &original.content else {
        return Err("original source is not retained".into());
    };
    assert_eq!(retained.media_type().as_str(), expected_media_type);
    let stored_bytes = mneme_store::payload::read(root, retained.digest())?;
    assert_eq!(stored_bytes.as_slice(), expected_bytes);

    let derived = view.source_at(derived_src, derived_rev)?;
    let expected_pin = mneme_core::SourcePin::new(orig_src, orig_rev);
    assert_eq!(derived.acquisition, mneme_core::Acquisition::Derived);
    assert_eq!(derived.derived_from, Some(expected_pin));
    let derivation = derived.derivation.ok_or("missing derivation metadata")?;
    assert_eq!(derivation.source(), expected_pin);
    assert_eq!(derivation.backend().as_str(), "office-ooxml");
    Ok((derived_src, derived_rev))
}

fn assert_recall_finds_passage(
    root: &std::path::Path,
    query: &str,
    expected_needle: &str,
    expected_source: mneme_core::RecordId,
    expected_revision: mneme_core::RevisionId,
) -> TestResult {
    let mut ws = mneme_store::Workspace::open(root, mneme_store::WorkspaceConfig::default())?;
    let head = ws.current_revision()?;
    let mut recall = mneme_recall::Service::new(&mut ws);
    let mut request = mneme_recall::Request::lexical(
        "office-recall",
        scope_id()?,
        head,
        mneme_core::Timestamp::from_nanos(10_000),
        query,
    );
    request.access = mneme_memory::Access::Operator;
    let result = recall.recall(request)?;
    let hit = result
        .candidates
        .iter()
        .find(|candidate| candidate.text.contains(expected_needle))
        .ok_or_else(|| format!("expected recall hit containing {expected_needle:?}"))?;
    assert_eq!(hit.source, Some(expected_source));
    assert_eq!(hit.source_revision, Some(expected_revision));
    assert!(hit.span.is_some());
    Ok(())
}

fn synthetic_docx() -> TestResult<Vec<u8>> {
    let core_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>Cedar Storage Design Spec</dc:title>
</cp:coreProperties>"#;
    let doc_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Heading1"/></w:pPr>
      <w:r><w:t>Overview</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:t>Mneme retains immutable Office binaries &amp; indexes extracted Markdown.</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr>
      <w:r><w:t>Deterministic quartz_checkpoint_protocol verification</w:t></w:r>
    </w:p>
    <w:tbl>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Component</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Invariant</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>ZipReader</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Bounded 16 MiB cap</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
    build_zip(&[
        ZipEntrySpec::stored("docProps/core.xml", core_xml),
        ZipEntrySpec::deflated("word/document.xml", doc_xml),
    ])
}

fn synthetic_pptx() -> TestResult<Vec<u8>> {
    let slide1 = br#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:nvPr><p:ph type="ctrTitle"/></p:nvPr></p:nvSpPr>
      <p:txBody><a:p><a:r><a:t>Wave 18 Roadmap</a:t></a:r></a:p></p:txBody>
    </p:sp>
    <p:sp>
      <p:txBody><a:p><a:r><a:t>Slide one introduces obsidian_presentation_anchor</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;
    let slide2 = br#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:txBody><a:p><a:r><a:t>Slide Two Architecture</a:t></a:r></a:p></p:txBody>
    </p:sp>
    <p:sp>
      <p:txBody><a:p><a:r><a:t>Ordered before slide ten.</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;
    let slide10 = br#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp>
      <p:txBody><a:p><a:r><a:t>Closing remarks on amber_slide_ten_summary.</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;
    // Insert slide10 before slide2 intentionally to verify numeric sorting.
    build_zip(&[
        ZipEntrySpec::deflated("ppt/slides/slide10.xml", slide10),
        ZipEntrySpec::stored("ppt/slides/slide1.xml", slide1),
        ZipEntrySpec::deflated("ppt/slides/slide2.xml", slide2),
    ])
}

fn synthetic_xlsx() -> TestResult<Vec<u8>> {
    let workbook = br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="LatencySummary" sheetId="1" r:id="rId1"/>
    <sheet name="Budgets" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Target="worksheets/sheet2.xml"/>
</Relationships>"#;
    let shared_strings = br#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="4" uniqueCount="4">
  <si><t>Operation</t></si>
  <si><t>P99Ms</t></si>
  <si><t>cobalt_sheet_recall_op</t></si>
  <si><t>Approved</t></si>
</sst>"#;
    let sheet1 = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="s"><v>0</v></c>
      <c r="B1" t="s"><v>1</v></c>
      <c r="C1" t="s"><v>3</v></c>
    </row>
    <row r="2">
      <c r="A2" t="s"><v>2</v></c>
      <c r="B2"><v>14.5</v></c>
      <c r="C2" t="b"><v>1</v></c>
    </row>
  </sheetData>
</worksheet>"#;
    let sheet2 = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="inlineStr"><is><t>Category</t></is></c>
      <c r="B1" t="inlineStr"><is><t>LimitKiB</t></is></c>
    </row>
    <row r="2">
      <c r="A2" t="inlineStr"><is><t>zip_archive_cap</t></is></c>
      <c r="B2"><v>16384</v></c>
    </row>
  </sheetData>
</worksheet>"#;
    build_zip(&[
        ZipEntrySpec::deflated("xl/workbook.xml", workbook),
        ZipEntrySpec::stored("xl/_rels/workbook.xml.rels", rels),
        ZipEntrySpec::deflated("xl/sharedStrings.xml", shared_strings),
        ZipEntrySpec::deflated("xl/worksheets/sheet1.xml", sheet1),
        ZipEntrySpec::deflated("xl/worksheets/sheet2.xml", sheet2),
    ])
}

#[test]
fn docx_pptx_xlsx_import_retains_originals_and_enables_recall() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    let root_str = root.to_str().ok_or("utf8 root")?;
    init_workspace(&root)?;

    // 1. Import `.docx` via `--from-file` (plus dry-run and idempotent replay).
    let docx_bytes = synthetic_docx()?;
    let docx_file = dir.path().join("design.docx");
    std::fs::write(&docx_file, &docx_bytes)?;
    let docx_path_str = docx_file.to_str().ok_or("utf8 docx")?;

    let dry = run_mneme(&[
        "document",
        "import",
        "--from-file",
        docx_path_str,
        root_str,
        "docs/design.docx",
        "--scope",
        SCOPE,
        "--actor",
        ACTOR,
        "--idempotency-key",
        "office-docx-dry",
        "--dry-run",
    ])?;
    assert!(
        dry.status.success(),
        "dry-run failed: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_json: serde_json::Value = serde_json::from_slice(&dry.stdout)?;
    assert_eq!(dry_json["valid"], true);
    assert_eq!(dry_json["officeFormat"], "docx");

    let docx_out = run_mneme(&[
        "document",
        "import",
        "--from-file",
        docx_path_str,
        root_str,
        "docs/design.docx",
        "--scope",
        SCOPE,
        "--actor",
        ACTOR,
        "--idempotency-key",
        "office-docx-1",
    ])?;
    assert!(
        docx_out.status.success(),
        "docx import failed: {}",
        String::from_utf8_lossy(&docx_out.stderr)
    );
    let docx_json: serde_json::Value = serde_json::from_slice(&docx_out.stdout)?;
    assert_eq!(docx_json["officeFormat"], "docx");
    assert_eq!(docx_json["originalRetained"], true);
    assert_eq!(docx_json["path"], "docs/design.docx.md");

    let (docx_derived_src, docx_derived_rev) = verify_retained_original_and_provenance(
        &root,
        &docx_json,
        &docx_bytes,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    )?;
    assert_recall_finds_passage(
        &root,
        "quartz_checkpoint_protocol",
        "quartz_checkpoint_protocol",
        docx_derived_src,
        docx_derived_rev,
    )?;
    assert_recall_finds_passage(
        &root,
        "ZipReader",
        "Bounded 16 MiB cap",
        docx_derived_src,
        docx_derived_rev,
    )?;

    // Idempotent replay with same key produces identical document revision & original digest.
    let docx_replay = run_mneme(&[
        "document",
        "import",
        "--from-file",
        docx_path_str,
        root_str,
        "docs/design.docx",
        "--scope",
        SCOPE,
        "--actor",
        ACTOR,
        "--idempotency-key",
        "office-docx-1",
    ])?;
    assert!(docx_replay.status.success());
    let docx_replay_json: serde_json::Value = serde_json::from_slice(&docx_replay.stdout)?;
    assert_eq!(docx_replay_json["documentId"], docx_json["documentId"]);
    assert_eq!(
        docx_replay_json["documentRevision"],
        docx_json["documentRevision"]
    );
    assert_eq!(
        docx_replay_json["originalDigest"],
        docx_json["originalDigest"]
    );

    // 2. Import `.pptx` directly from workspace `working/` directory.
    let pptx_bytes = synthetic_pptx()?;
    let working_decks = root.join("working/decks");
    std::fs::create_dir_all(&working_decks)?;
    std::fs::write(working_decks.join("roadmap.pptx"), &pptx_bytes)?;

    let pptx_out = run_mneme(&[
        "document",
        "import",
        root_str,
        "decks/roadmap.pptx",
        "--scope",
        SCOPE,
        "--actor",
        ACTOR,
        "--idempotency-key",
        "office-pptx-1",
    ])?;
    assert!(
        pptx_out.status.success(),
        "pptx import failed: {}",
        String::from_utf8_lossy(&pptx_out.stderr)
    );
    let pptx_json: serde_json::Value = serde_json::from_slice(&pptx_out.stdout)?;
    assert_eq!(pptx_json["officeFormat"], "pptx");
    assert_eq!(pptx_json["originalRetained"], true);
    assert_eq!(pptx_json["path"], "decks/roadmap.pptx.md");

    let (pptx_derived_src, pptx_derived_rev) = verify_retained_original_and_provenance(
        &root,
        &pptx_json,
        &pptx_bytes,
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    )?;
    assert_recall_finds_passage(
        &root,
        "obsidian_presentation_anchor",
        "obsidian_presentation_anchor",
        pptx_derived_src,
        pptx_derived_rev,
    )?;
    assert_recall_finds_passage(
        &root,
        "amber_slide_ten_summary",
        "amber_slide_ten_summary",
        pptx_derived_src,
        pptx_derived_rev,
    )?;

    // Verify slide numeric order in preview HTML (`Slide 2` before `Slide 10`).
    let pptx_doc_id = pptx_json["documentId"].as_str().ok_or("pptx documentId")?;
    let pptx_preview = run_mneme(&["document", "preview", root_str, pptx_doc_id])?;
    assert!(pptx_preview.status.success());
    let pptx_preview_json: serde_json::Value = serde_json::from_slice(&pptx_preview.stdout)?;
    let pptx_html = pptx_preview_json["html"].as_str().ok_or("pptx html")?;
    let pos_s2 = pptx_html
        .find("Slide 2: Slide Two Architecture")
        .ok_or("missing Slide 2 in preview")?;
    let pos_s10 = pptx_html
        .find("Slide 10")
        .ok_or("missing Slide 10 in preview")?;
    assert!(pos_s2 < pos_s10);

    // 3. Import `.xlsx` via `--from-file` with sharedStrings + multiple worksheets.
    let xlsx_bytes = synthetic_xlsx()?;
    let xlsx_file = dir.path().join("metrics.xlsx");
    std::fs::write(&xlsx_file, &xlsx_bytes)?;
    let xlsx_path_str = xlsx_file.to_str().ok_or("utf8 xlsx")?;

    let xlsx_out = run_mneme(&[
        "document",
        "import",
        "--from-file",
        xlsx_path_str,
        root_str,
        "sheets/metrics.xlsx",
        "--scope",
        SCOPE,
        "--actor",
        ACTOR,
        "--idempotency-key",
        "office-xlsx-1",
    ])?;
    assert!(
        xlsx_out.status.success(),
        "xlsx import failed: {}",
        String::from_utf8_lossy(&xlsx_out.stderr)
    );
    let xlsx_json: serde_json::Value = serde_json::from_slice(&xlsx_out.stdout)?;
    assert_eq!(xlsx_json["officeFormat"], "xlsx");
    assert_eq!(xlsx_json["originalRetained"], true);
    assert_eq!(xlsx_json["path"], "sheets/metrics.xlsx.md");

    let (xlsx_derived_src, xlsx_derived_rev) = verify_retained_original_and_provenance(
        &root,
        &xlsx_json,
        &xlsx_bytes,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    )?;
    assert_recall_finds_passage(
        &root,
        "cobalt_sheet_recall_op",
        "cobalt_sheet_recall_op",
        xlsx_derived_src,
        xlsx_derived_rev,
    )?;
    assert_recall_finds_passage(
        &root,
        "zip_archive_cap",
        "zip_archive_cap",
        xlsx_derived_src,
        xlsx_derived_rev,
    )?;

    // 4. Workspace verify confirms full cryptographic soundness across all retained originals & derived blobs.
    let verified = run_mneme(&["workspace", "verify", root_str])?;
    assert!(
        verified.status.success(),
        "workspace verify failed: {}",
        String::from_utf8_lossy(&verified.stderr)
    );
    let verify_json: serde_json::Value = serde_json::from_slice(&verified.stdout)?;
    assert_eq!(verify_json["healthy"], true);
    Ok(())
}

#[test]
fn office_import_rejects_traversal_encryption_zip_bombs_and_malformed_archives() -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("vault");
    let root_str = root.to_str().ok_or("utf8 root")?;
    init_workspace(&root)?;

    let before_status = run_mneme(&["workspace", "status", root_str])?;
    let before_json: serde_json::Value = serde_json::from_slice(&before_status.stdout)?;
    let initial_seq = before_json["sequence"].as_u64().ok_or("initial sequence")?;

    let valid_doc_xml =
        br#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>"#;

    // 1. Path traversal (`..`) inside ZIP entry name.
    let traversal_zip = build_zip(&[
        ZipEntrySpec::stored("word/document.xml", valid_doc_xml),
        ZipEntrySpec::stored("../escape.txt", b"boom"),
    ])?;

    // 2. Absolute entry path inside ZIP.
    let absolute_zip = build_zip(&[
        ZipEntrySpec::stored("word/document.xml", valid_doc_xml),
        ZipEntrySpec::stored("/etc/passwd", b"root"),
    ])?;

    // 3. Encrypted entry (general-purpose bit 0 set).
    let mut encrypted_entry = ZipEntrySpec::stored("word/document.xml", valid_doc_xml);
    encrypted_entry.flags = 0x0001;
    let encrypted_zip = build_zip(&[encrypted_entry])?;

    // 4. Zip bomb exceeding 16 MiB decompressed size (17 MiB zeros deflated into ~17 KiB).
    let bomb_data = vec![b'A'; 17 * 1024 * 1024];
    let declared_bomb = build_zip(&[ZipEntrySpec::deflated("word/document.xml", &bomb_data)])?;

    // 5. Lying-header zip bomb (claims uncompressed size = 100 bytes, stream expands to 17 MiB).
    let mut lying_entry = ZipEntrySpec::deflated("word/document.xml", &bomb_data);
    lying_entry.override_uncompressed = Some(100);
    let lying_bomb = build_zip(&[lying_entry])?;

    // 6. Excessive entry count (> 256 entries).
    let many_names: Vec<String> = (0..257).map(|i| format!("extra/f{i}.txt")).collect();
    let many_specs: Vec<ZipEntrySpec<'_>> = many_names
        .iter()
        .map(|name| ZipEntrySpec::stored(name.as_str(), b"x"))
        .collect();
    let too_many_zip = build_zip(&many_specs)?;

    // 7. Corrupted CRC-32 checksum.
    let mut bad_crc_entry = ZipEntrySpec::stored("word/document.xml", valid_doc_xml);
    bad_crc_entry.override_crc = Some(0xdead_beef);
    let bad_crc_zip = build_zip(&[bad_crc_entry])?;

    // 8. Unsupported compression method (9 = Deflate64).
    let mut bad_method_entry = ZipEntrySpec::stored("word/document.xml", valid_doc_xml);
    bad_method_entry.override_method = Some(9);
    let bad_method_zip = build_zip(&[bad_method_entry])?;

    // 9. Disallowed XML DOCTYPE / ENTITY (XXE defense).
    let xxe_xml = br#"<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY xxe "boom">]><w:document><w:body><w:p><w:r><w:t>&xxe;</w:t></w:r></w:p></w:body></w:document>"#;
    let xxe_zip = build_zip(&[ZipEntrySpec::stored("word/document.xml", xxe_xml)])?;

    // 10. Truncated / non-ZIP garbage.
    let garbage = b"not a zip archive at all".to_vec();

    // 11. Valid ZIP missing `word/document.xml`.
    let missing_doc_zip = build_zip(&[ZipEntrySpec::stored("readme.txt", b"hello")])?;

    let cases: [(&str, &str, Vec<u8>); 11] = [
        ("traversal.docx", "docs/traversal.docx", traversal_zip),
        ("absolute.docx", "docs/absolute.docx", absolute_zip),
        ("encrypted.docx", "docs/encrypted.docx", encrypted_zip),
        ("bomb.docx", "docs/bomb.docx", declared_bomb),
        ("lying-bomb.docx", "docs/lying-bomb.docx", lying_bomb),
        ("too-many.docx", "docs/too-many.docx", too_many_zip),
        ("bad-crc.docx", "docs/bad-crc.docx", bad_crc_zip),
        ("bad-method.docx", "docs/bad-method.docx", bad_method_zip),
        ("xxe.docx", "docs/xxe.docx", xxe_zip),
        ("garbage.docx", "docs/garbage.docx", garbage),
        ("missing-doc.docx", "docs/missing-doc.docx", missing_doc_zip),
    ];

    for (idx, (filename, logical_path, bytes)) in cases.iter().enumerate() {
        let file_path = dir.path().join(filename);
        std::fs::write(&file_path, bytes)?;
        let key = format!("reject-case-{idx}");
        let output = run_mneme(&[
            "document",
            "import",
            "--from-file",
            file_path.to_str().ok_or("utf8 bad file")?,
            root_str,
            logical_path,
            "--scope",
            SCOPE,
            "--actor",
            ACTOR,
            "--idempotency-key",
            &key,
        ])?;
        assert!(
            !output.status.success(),
            "expected fail-closed rejection for {filename}, stdout={}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    // 12. Out-of-bounds sharedStrings index in `.xlsx` fails closed.
    let bad_xlsx = build_zip(&[
        ZipEntrySpec::stored("xl/sharedStrings.xml", br#"<?xml version="1.0"?><sst><si><t>OnlyOne</t></si></sst>"#),
        ZipEntrySpec::stored("xl/worksheets/sheet1.xml", br#"<?xml version="1.0"?><worksheet><sheetData><row r="1"><c r="A1" t="s"><v>99</v></c></row></sheetData></worksheet>"#),
    ])?;
    let bad_xlsx_file = dir.path().join("bad-sst.xlsx");
    std::fs::write(&bad_xlsx_file, &bad_xlsx)?;
    let bad_xlsx_out = run_mneme(&[
        "document",
        "import",
        "--from-file",
        bad_xlsx_file.to_str().ok_or("utf8 bad xlsx")?,
        root_str,
        "sheets/bad-sst.xlsx",
        "--scope",
        SCOPE,
        "--actor",
        ACTOR,
        "--idempotency-key",
        "reject-bad-sst",
    ])?;
    assert!(!bad_xlsx_out.status.success());

    // Confirm ZERO workspace mutations occurred from any rejected archive.
    let after_status = run_mneme(&["workspace", "status", root_str])?;
    let after_json: serde_json::Value = serde_json::from_slice(&after_status.stdout)?;
    assert_eq!(after_json["sequence"].as_u64(), Some(initial_seq));

    let verified = run_mneme(&["workspace", "verify", root_str])?;
    assert!(verified.status.success());
    let verify_json: serde_json::Value = serde_json::from_slice(&verified.stdout)?;
    assert_eq!(verify_json["healthy"], true);
    Ok(())
}
