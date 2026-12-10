//! Source-first Office Open XML (`.docx`, `.pptx`, `.xlsx`) document import (`#76`).

mod extract;
mod xml;
mod zip;

use sha2::Digest;

pub(super) use extract::OfficeFormat;

const EXTRACTOR_BACKEND: &str = "office-ooxml";
const EXTRACTOR_VERSION: &str = "mneme-office/v1";

/// Detect whether this `mneme document import` targets an Office Open XML archive.
pub(super) fn detect_format(
    logical_path: &str,
    from_file: Option<&std::path::Path>,
) -> Option<OfficeFormat> {
    OfficeFormat::from_path(logical_path).or_else(|| from_file.and_then(OfficeFormat::from_os_path))
}

/// Execute source-first Office import (retaining original binary + derived searchable Markdown).
pub(super) fn run_import(
    args: super::ImportArgs,
    format: OfficeFormat,
) -> Result<std::process::ExitCode, crate::CliError> {
    if args.actor.trim().is_empty() || args.idempotency_key.trim().is_empty() {
        return Err(crate::CliError::Message(
            "actor and idempotency key are required".to_owned(),
        ));
    }
    let relative = super::stage::validate_logical_path(&args.path)?;
    let (original_path, derived_path) =
        resolve_paths(&args.path, args.from_file.as_deref(), format)?;
    let _ = super::stage::validate_logical_path(&derived_path)?;

    let bytes = read_office_bytes(&args, &relative)?;
    let fallback_title = args
        .title
        .as_deref()
        .map(str::to_owned)
        .unwrap_or_else(|| title_from_path(&original_path));
    let mut extracted = extract::extract_office(format, &bytes, &fallback_title)
        .map_err(crate::CliError::Message)?;
    if let Some(explicit) = args
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        extracted.title = explicit.to_owned();
    }

    let original_digest = mneme_core::ContentDigest::of_source_bytes(&bytes);
    let mode = args.mode();
    let scope = super::parse_scope(&args.scope)?;
    let document_id = args
        .document
        .as_deref()
        .map(super::parse_record)
        .transpose()?;

    match mode {
        super::ImportMode::DryRun => run_dry_run(DryRunInput {
            root: &args.root,
            actor: args.actor,
            scope,
            idempotency_key: args.idempotency_key,
            document_id,
            derived_path,
            original_path,
            format,
            original_digest,
            extracted,
        }),
        super::ImportMode::Commit => run_commit(CommitInput {
            root: &args.root,
            actor: args.actor,
            scope,
            idempotency_key: args.idempotency_key,
            document_id,
            derived_path,
            original_path,
            format,
            bytes,
            original_digest,
            extracted,
        }),
    }
}

struct DryRunInput<'a> {
    root: &'a std::path::Path,
    actor: String,
    scope: mneme_core::ScopeId,
    idempotency_key: String,
    document_id: Option<mneme_core::RecordId>,
    derived_path: String,
    original_path: String,
    format: OfficeFormat,
    original_digest: mneme_core::ContentDigest,
    extracted: extract::ExtractedOffice,
}

fn run_dry_run(input: DryRunInput<'_>) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = super::open_read_only(input.root)?;
    let base_revision = workspace.current_revision().map_err(super::store_error)?;
    let request = mneme_doc::ImportRequest {
        actor: input.actor,
        scope: input.scope,
        base_revision,
        idempotency_key: input.idempotency_key,
        document_id: input.document_id,
        path: input.derived_path,
        title: Some(input.extracted.title),
        policy: super::import_policy(),
        render_config: super::render_config(),
    };
    let validated = mneme_doc::Documents::new(&mut workspace)
        .validate_source(request, input.extracted.markdown.as_bytes())
        .map_err(super::document_error)?;
    let mut json = super::validated_json(&validated);
    if let Some(obj) = json.as_object_mut() {
        obj.insert(
            "officeFormat".to_owned(),
            serde_json::json!(input.format.as_str()),
        );
        obj.insert(
            "originalPath".to_owned(),
            serde_json::json!(input.original_path),
        );
        obj.insert(
            "originalDigest".to_owned(),
            serde_json::json!(input.original_digest.to_hex()),
        );
        obj.insert(
            "originalMediaType".to_owned(),
            serde_json::json!(input.format.media_type()),
        );
        obj.insert(
            "extractedBytes".to_owned(),
            serde_json::json!(input.extracted.markdown.len()),
        );
    }
    crate::print_json(&json)?;
    if validated.valid {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::from(2))
    }
}

struct CommitInput<'a> {
    root: &'a std::path::Path,
    actor: String,
    scope: mneme_core::ScopeId,
    idempotency_key: String,
    document_id: Option<mneme_core::RecordId>,
    derived_path: String,
    original_path: String,
    format: OfficeFormat,
    bytes: Vec<u8>,
    original_digest: mneme_core::ContentDigest,
    extracted: extract::ExtractedOffice,
}

fn run_commit(input: CommitInput<'_>) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = super::open(input.root)?;
    let original_pin = retain_original_binary(
        &mut workspace,
        OriginalRetention {
            actor: &input.actor,
            scope: &input.scope,
            idempotency_key: &input.idempotency_key,
            original_path: &input.original_path,
            format: input.format,
            bytes: &input.bytes,
            digest: input.original_digest,
        },
    )?;

    let derivation =
        mneme_core::DerivedAcquisition::new(original_pin, EXTRACTOR_BACKEND, EXTRACTOR_VERSION)
            .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let base_revision = workspace.current_revision().map_err(super::store_error)?;
    let request = mneme_doc::ImportRequest {
        actor: input.actor,
        scope: input.scope,
        base_revision,
        idempotency_key: input.idempotency_key,
        document_id: input.document_id,
        path: input.derived_path,
        title: Some(input.extracted.title),
        policy: super::import_policy(),
        render_config: super::render_config(),
    };
    let revision = mneme_doc::Documents::new(&mut workspace)
        .save_derived_source(request, input.extracted.markdown.as_bytes(), &derivation)
        .map_err(super::document_error)?;

    let mut json = super::revision_json(&revision);
    if let Some(obj) = json.as_object_mut() {
        obj.insert(
            "officeFormat".to_owned(),
            serde_json::json!(input.format.as_str()),
        );
        obj.insert("originalRetained".to_owned(), serde_json::json!(true));
        obj.insert(
            "originalPath".to_owned(),
            serde_json::json!(input.original_path),
        );
        obj.insert(
            "originalSource".to_owned(),
            serde_json::json!(original_pin.source().to_hex()),
        );
        obj.insert(
            "originalSourceRevision".to_owned(),
            serde_json::json!(original_pin.revision().to_hex()),
        );
        obj.insert(
            "originalDigest".to_owned(),
            serde_json::json!(input.original_digest.to_hex()),
        );
        obj.insert(
            "originalMediaType".to_owned(),
            serde_json::json!(input.format.media_type()),
        );
        obj.insert(
            "extractedBytes".to_owned(),
            serde_json::json!(input.extracted.markdown.len()),
        );
    }
    super::print(&json)
}

struct OriginalRetention<'a> {
    actor: &'a str,
    scope: &'a mneme_core::ScopeId,
    idempotency_key: &'a str,
    original_path: &'a str,
    format: OfficeFormat,
    bytes: &'a [u8],
    digest: mneme_core::ContentDigest,
}

fn retain_original_binary(
    workspace: &mut mneme_store::Workspace,
    retention: OriginalRetention<'_>,
) -> Result<mneme_core::SourcePin, crate::CliError> {
    let record_seed = format!(
        "mneme.office.original.record:{}:{}",
        retention.scope, retention.original_path
    );
    let revision_seed = format!(
        "mneme.office.original.revision:{}:{}:{}",
        retention.scope,
        retention.original_path,
        retention.digest.to_hex()
    );
    let record_id = mneme_core::RecordId::from_bytes(deterministic_id_bytes(&record_seed));
    let revision_id = mneme_core::RevisionId::from_bytes(deterministic_id_bytes(&revision_seed));

    let existing = workspace
        .current_record(record_id)
        .map_err(super::store_error)?;
    if let Some(current) = existing.as_ref()
        && current.revision_id == revision_id
    {
        return Ok(mneme_core::SourcePin::new(record_id, revision_id));
    }

    let (mut draft, blob) = mneme_memory::build_source_with_provenance(
        record_id,
        revision_id,
        retention.scope,
        mneme_memory::SourceOptions {
            bytes: retention.bytes,
            media_type: retention.format.media_type(),
            entity: None,
            path_hint: Some(retention.original_path),
        },
        mneme_memory::SourceProvenance {
            acquisition: mneme_core::Acquisition::Imported,
            derivation: None,
            derived_from: None,
            media_extent: None,
            media_transform: None,
            media_frame: None,
            ink_inventory: None,
            correction: None,
        },
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    draft.predecessor = existing.map(|record| record.revision_id);

    mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: retention.actor.to_owned(),
            scope: retention.scope.clone(),
            idempotency_key: format!("office-original:{}", retention.idempotency_key),
            records: vec![draft],
            source_blobs: vec![blob],
            publications: Vec::new(),
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    Ok(mneme_core::SourcePin::new(record_id, revision_id))
}

fn read_office_bytes(
    args: &super::ImportArgs,
    relative: &std::path::Path,
) -> Result<Vec<u8>, crate::CliError> {
    if let Some(source) = args.from_file.as_deref() {
        return super::stage::read_external_source(source);
    }
    let target = super::stage::resolve_working_target(&args.root, relative, &args.path)?;
    super::stage::read_external_source(&target)
}

fn resolve_paths(
    logical_path: &str,
    from_file: Option<&std::path::Path>,
    format: OfficeFormat,
) -> Result<(String, String), crate::CliError> {
    let lower = logical_path.to_ascii_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        let original = from_file
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{logical_path}.{}", format.as_str()));
        return Ok((original, logical_path.to_owned()));
    }
    Ok((logical_path.to_owned(), format!("{logical_path}.md")))
}

fn title_from_path(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.rsplit_once('.')
        .map_or(file, |(stem, _)| stem)
        .to_owned()
}

fn deterministic_id_bytes(seed: &str) -> [u8; 16] {
    let digest = sha2::Sha256::digest(seed.as_bytes());
    let mut out = [0_u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::extract::{OfficeFormat, extract_office};
    use super::zip::ZipArchive;

    fn build_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data, deflate) in entries {
            let local_offset = u32::try_from(out.len()).unwrap_or(0);
            let (method, payload) = if deflate {
                let mut encoder =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                let _ = encoder.write_all(data);
                let compressed = encoder.finish().unwrap_or_default();
                (8_u16, compressed)
            } else {
                (0_u16, data.to_vec())
            };
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let crc_val = crc.sum();
            let name_bytes = name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).unwrap_or(0);
            let comp_len = u32::try_from(payload.len()).unwrap_or(0);
            let uncomp_len = u32::try_from(data.len()).unwrap_or(0);

            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0x0800_u16.to_le_bytes());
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
            cd.extend_from_slice(&0x0800_u16.to_le_bytes());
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
        let cd_offset = u32::try_from(out.len()).unwrap_or(0);
        let cd_size = u32::try_from(cd.len()).unwrap_or(0);
        let count = u16::try_from(entries.len()).unwrap_or(0);
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    #[test]
    fn zip_rejects_traversal_absolute_and_excess_entries() {
        let traversal = build_zip(&[("../evil.xml", b"<a/>", false)]);
        assert!(ZipArchive::parse(&traversal).is_err());

        let absolute = build_zip(&[("/etc/passwd", b"root", false)]);
        assert!(ZipArchive::parse(&absolute).is_err());

        let backslash = build_zip(&[("word\\document.xml", b"<a/>", false)]);
        assert!(ZipArchive::parse(&backslash).is_err());

        let names: Vec<String> = (0..257).map(|i| format!("entry-{i}.txt")).collect();
        let many: Vec<(&str, &[u8], bool)> = names
            .iter()
            .map(|name| (name.as_str(), b"x".as_slice(), false))
            .collect();
        let too_many = build_zip(&many);
        assert!(ZipArchive::parse(&too_many).is_err());
    }

    #[test]
    fn docx_pptx_xlsx_extract_markdown_cleanly() -> Result<(), String> {
        let docx = build_zip(&[(
            "word/document.xml",
            br#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Architecture</w:t></w:r></w:p><w:p><w:r><w:t>Source-first retention &amp; recall.</w:t></w:r></w:p></w:body></w:document>"#,
            true,
        )]);
        let extracted_docx = extract_office(OfficeFormat::Docx, &docx, "Spec")?;
        assert!(extracted_docx.markdown.contains("# Spec"));
        assert!(extracted_docx.markdown.contains("## Architecture"));
        assert!(
            extracted_docx
                .markdown
                .contains("Source-first retention & recall.")
        );

        let pptx = build_zip(&[
            (
                "ppt/slides/slide10.xml",
                br#"<?xml version="1.0"?><p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Tenth slide body</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#,
                true,
            ),
            (
                "ppt/slides/slide2.xml",
                br#"<?xml version="1.0"?><p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Second Title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#,
                false,
            ),
        ]);
        let extracted_pptx = extract_office(OfficeFormat::Pptx, &pptx, "Deck")?;
        let idx2 = extracted_pptx
            .markdown
            .find("## Slide 2: Second Title")
            .ok_or("missing slide 2")?;
        let idx10 = extracted_pptx
            .markdown
            .find("## Slide 10")
            .ok_or("missing slide 10")?;
        assert!(idx2 < idx10);

        let xlsx = build_zip(&[
            (
                "xl/sharedStrings.xml",
                br#"<?xml version="1.0"?><sst><si><t>Metric</t></si><si><t>Latency</t></si></sst>"#,
                true,
            ),
            (
                "xl/worksheets/sheet1.xml",
                br#"<?xml version="1.0"?><worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>Value</t></is></c></row><row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2"><v>42</v></c></row></sheetData></worksheet>"#,
                true,
            ),
        ]);
        let extracted_xlsx = extract_office(OfficeFormat::Xlsx, &xlsx, "Bench")?;
        assert!(extracted_xlsx.markdown.contains("| Metric | Value |"));
        assert!(extracted_xlsx.markdown.contains("| Latency | 42 |"));
        Ok(())
    }
}
