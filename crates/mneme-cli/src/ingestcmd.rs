//! Identifier-driven bibliographic ingestion (`mneme ingest --arxiv / --doi`).
//!
//! Resolves canonical bibliographic metadata from explicit operator-invoked
//! commands (never during preview or recall), generates a deterministic
//! citation key (`citekey`), and commits idempotent `Entity`, `SourceRevision`,
//! and source-first AsciiDoc `Document` records with immutable provenance.

pub(crate) mod identifier;
pub(crate) mod metadata;
pub(crate) mod transport;

use std::collections::{BTreeMap, BTreeSet};

use sha2::Digest;

use transport::HttpTransport;

/// Exactly-one bibliographic identifier selector.
#[derive(clap::Args)]
#[group(required = true, multiple = false)]
pub(crate) struct IdentifierSelector {
    /// arXiv identifier (e.g. `2611.18859`, `arXiv:2611.18859v1`, or `hep-th/9901001`).
    #[arg(long)]
    pub(crate) arxiv: Option<String>,
    /// Digital Object Identifier (e.g. `10.48550/arXiv.2611.18859`).
    #[arg(long)]
    pub(crate) doi: Option<String>,
}

/// Optional conversion target for `--convert`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ConvertTarget {
    Adoc,
    Epub,
    Both,
}

impl ConvertTarget {
    fn into_convert_format(self) -> crate::pagescmd::convert::Format {
        match self {
            ConvertTarget::Adoc => crate::pagescmd::convert::Format::Adoc,
            ConvertTarget::Epub => crate::pagescmd::convert::Format::Epub,
            ConvertTarget::Both => crate::pagescmd::convert::Format::Both,
        }
    }
}

/// CLI arguments for `mneme ingest`.
#[derive(clap::Args)]
pub(crate) struct IngestArgs {
    /// Workspace root directory.
    pub(crate) root: std::path::PathBuf,
    #[command(flatten)]
    pub(crate) selector: IdentifierSelector,
    /// Target workspace scope as `class:local`.
    #[arg(long)]
    pub(crate) scope: String,
    /// Principal recorded as the committer.
    #[arg(long, default_value = "local-operator")]
    pub(crate) actor: String,
    /// Explicit idempotency key for the workspace commit.
    #[arg(long)]
    pub(crate) idempotency_key: Option<String>,
    /// Download and retain the open-access PDF as an immutable `SourceRevision` blob.
    #[arg(long)]
    pub(crate) retain_pdf: bool,
    /// Optional conversion target for the retained PDF (`adoc`, `epub`, or `both`).
    #[arg(long, value_enum)]
    pub(crate) convert: Option<ConvertTarget>,
    /// Fetch and normalize metadata without mutating the workspace.
    #[arg(long)]
    pub(crate) dry_run: bool,
    /// Override arXiv Atom API base URL (for deterministic offline testing).
    #[arg(long, hide = true)]
    pub(crate) arxiv_api_base: Option<String>,
    /// Override CrossRef DOI API base URL (for deterministic offline testing).
    #[arg(long, hide = true)]
    pub(crate) doi_api_base: Option<String>,
    /// Override arXiv PDF base URL (for deterministic offline testing).
    #[arg(long, hide = true)]
    pub(crate) arxiv_pdf_base: Option<String>,
}

/// Execute `mneme ingest`.
pub(crate) fn run(args: IngestArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let id = parse_selector(&args.selector).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    if args.actor.trim().is_empty() {
        return Err(crate::CliError::Message(
            "--actor must not be empty".to_owned(),
        ));
    }

    let overrides = metadata::EndpointOverrides {
        arxiv_api_base: args.arxiv_api_base,
        doi_api_base: args.doi_api_base,
        arxiv_pdf_base: args.arxiv_pdf_base,
    };

    let transport = transport::Curl;
    let meta = metadata::fetch(&transport, &id, &overrides).map_err(crate::CliError::Message)?;
    let mut workspace = if args.dry_run {
        mneme_store::Workspace::open_read_only(&args.root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?
    } else {
        crate::open_workspace(&args.root)?
    };

    let mut receipt = ingest_with_transport(
        &mut workspace,
        &args.root,
        &scope,
        args.actor.trim(),
        args.idempotency_key.as_deref(),
        &meta,
        if args.retain_pdf {
            PdfMode::Retain(&transport)
        } else {
            PdfMode::MetadataOnly
        },
        if args.dry_run {
            ExecutionMode::DryRun
        } else {
            ExecutionMode::Commit
        },
    )?;

    drop(workspace);

    if let Some(target) = args.convert {
        let Some(pdf_id_hex) = receipt["pdf_source_id"].as_str() else {
            return Err(crate::CliError::Message(
                "--convert requires a retained PDF (pass --retain-pdf)".to_owned(),
            ));
        };
        let Some(pdf_rev_hex) = receipt["pdf_source_revision"].as_str() else {
            return Err(crate::CliError::Message(
                "--convert requires a retained PDF revision (pass --retain-pdf)".to_owned(),
            ));
        };
        if !args.dry_run {
            let pdf_id = mneme_core::RecordId::from_hex(pdf_id_hex)
                .map_err(|msg| crate::CliError::Message(msg.to_owned()))?;
            let pdf_rev = mneme_core::RevisionId::from_hex(pdf_rev_hex)
                .map_err(|msg| crate::CliError::Message(msg.to_owned()))?;
            let citekey = receipt["citekey"].as_str().unwrap_or(&meta.citekey);
            let derived_path = format!("derived/{citekey}.adoc");
            let converted = crate::pagescmd::convert::export_source(
                &args.root,
                args.actor.trim(),
                &scope,
                mneme_core::SourcePin::new(pdf_id, pdf_rev),
                crate::pagescmd::convert::Options {
                    format: target.into_convert_format(),
                    backend: crate::pagescmd::convert::Backend::Auto,
                    out: None,
                    allow_network: false,
                    source_url: Some(meta.source_url.as_str()),
                    title: Some(meta.title.as_str()),
                    path: Some(&derived_path),
                    retain_epub: matches!(target, ConvertTarget::Epub | ConvertTarget::Both),
                },
            )?;
            let updated_rev =
                mneme_store::Workspace::open_read_only(&args.root, crate::workspace_config())
                    .and_then(|ws| ws.current_revision())
                    .map_err(|error| crate::CliError::Message(error.to_string()))?;
            if let Some(obj) = receipt.as_object_mut() {
                obj.insert(
                    "workspace_revision".to_owned(),
                    serde_json::Value::String(updated_rev.to_hex()),
                );
                obj.insert("converted".to_owned(), converted);
            }
        }
    }

    crate::print_json(&receipt)?;
    Ok(std::process::ExitCode::SUCCESS)
}

#[derive(Clone, Copy)]
pub(crate) enum PdfMode<'a> {
    MetadataOnly,
    Retain(&'a dyn HttpTransport),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExecutionMode {
    Commit,
    DryRun,
}

fn parse_selector(selector: &IdentifierSelector) -> Result<identifier::PaperId, String> {
    match (&selector.arxiv, &selector.doi) {
        (Some(raw), None) => identifier::parse_arxiv_id(raw),
        (None, Some(raw)) => identifier::parse_doi(raw),
        _ => Err("exactly one of --arxiv or --doi must be provided".to_owned()),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn ingest_with_transport(
    workspace: &mut mneme_store::Workspace,
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    actor: &str,
    idempotency_key: Option<&str>,
    meta: &metadata::Paper,
    pdf_mode: PdfMode<'_>,
    execution_mode: ExecutionMode,
) -> Result<serde_json::Value, crate::CliError> {
    let base_revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let (existing_entity, used_citekeys) = query_paper_entities(workspace, scope)?;
    let candidate_ext_ids = collect_external_ids(meta);

    let (entity_id, citekey, paper_key) = if let Some((matched_id, matched_citekey, matched_key)) =
        find_existing_paper(&existing_entity, &candidate_ext_ids)
    {
        (matched_id, matched_citekey, matched_key)
    } else {
        let disambiguated_citekey = disambiguate_citekey(&meta.citekey, &used_citekeys);
        let key = format!("mneme-paper-v1:{scope}:{}", meta.canonical_id);
        let id = deterministic_record_id(&format!("{key}:entity"));
        (id, disambiguated_citekey, key)
    };

    let entity_rev = deterministic_revision_id(&format!("{paper_key}:entity-rev-1"));
    let metadata_source_id = deterministic_record_id(&format!("{paper_key}:metadata-source"));
    let metadata_source_rev =
        deterministic_revision_id(&format!("{paper_key}:metadata-source-rev-1"));
    let pdf_source_id = deterministic_record_id(&format!("{paper_key}:pdf-source"));
    let pdf_source_rev = deterministic_revision_id(&format!("{paper_key}:pdf-source-rev-1"));

    let existing_entity_rec = lookup_record(workspace, entity_id)?;
    let existing_meta_rec = lookup_record(workspace, metadata_source_id)?;
    let existing_pdf_rec = lookup_record(workspace, pdf_source_id)?;
    let existing_doc = find_document_for_entity_indexed(workspace, scope, entity_id)?;
    let predicted_doc_id = deterministic_record_id(&format!("{paper_key}:document"));

    let needs_entity = existing_entity_rec.is_none();
    let needs_metadata_source = existing_meta_rec.is_none();
    let needs_pdf_source = matches!(pdf_mode, PdfMode::Retain(_)) && existing_pdf_rec.is_none();
    let needs_document = existing_doc.is_none();

    let pdf_bytes = match (pdf_mode, needs_pdf_source) {
        (PdfMode::Retain(transport), true) => {
            let pdf_url = meta.pdf_url.as_deref().ok_or_else(|| {
                crate::CliError::Message(format!(
                    "no open-access PDF URL available for {}",
                    meta.canonical_id
                ))
            })?;
            let bytes = transport
                .get(pdf_url, "application/pdf", transport::MAX_PDF_BYTES)
                .map_err(crate::CliError::Message)?;
            if !bytes.starts_with(b"%PDF-") {
                return Err(crate::CliError::Message(format!(
                    "downloaded resource from {pdf_url} is not a valid PDF (missing %PDF- header)"
                )));
            }
            Some(bytes)
        }
        _ => None,
    };

    let doc_rel_path = existing_doc
        .as_ref()
        .and_then(|doc| doc.path.clone())
        .unwrap_or_else(|| format!("papers/{citekey}.adoc"));

    let pdf_pin = if let Some(rec) = &existing_pdf_rec {
        Some((rec.record_id, rec.revision_id))
    } else if pdf_bytes.is_some() || matches!(pdf_mode, PdfMode::Retain(_)) {
        Some((pdf_source_id, pdf_source_rev))
    } else {
        None
    };

    if execution_mode == ExecutionMode::DryRun {
        return Ok(build_receipt(
            meta,
            &citekey,
            entity_id,
            metadata_source_id,
            pdf_pin,
            existing_doc
                .as_ref()
                .map_or(predicted_doc_id, |doc| doc.document_id),
            &doc_rel_path,
            base_revision,
            IngestDisposition::DryRun,
        ));
    }

    let mut committed_revision = base_revision;
    let mut was_mutated = false;

    if needs_entity || needs_metadata_source || pdf_bytes.is_some() {
        let mut records = Vec::new();
        let mut source_blobs = Vec::new();

        if needs_entity {
            records.push(build_paper_entity_draft(
                entity_id, entity_rev, scope, meta, &citekey, &paper_key,
            ));
        }

        if needs_metadata_source {
            let metadata_json = serialize_metadata_provenance(meta, &citekey, scope)?;
            let path_hint = format!("papers/{citekey}/metadata.json");
            let (draft, blob) = mneme_memory::build_source_with_provenance(
                metadata_source_id,
                metadata_source_rev,
                scope,
                mneme_memory::SourceOptions {
                    bytes: &metadata_json,
                    media_type: "application/json",
                    entity: Some(entity_id),
                    path_hint: Some(&path_hint),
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
            records.push(draft);
            source_blobs.push(blob);
        }

        if let Some(bytes) = pdf_bytes.as_deref() {
            let page_count = crate::pagescmd::convert::pdf_page_count(bytes)
                .map_err(crate::CliError::Message)?;
            let path_hint = format!("papers/{citekey}/paper.pdf");
            let (draft, blob) = mneme_memory::build_source_with_provenance(
                pdf_source_id,
                pdf_source_rev,
                scope,
                mneme_memory::SourceOptions {
                    bytes,
                    media_type: "application/pdf",
                    entity: Some(entity_id),
                    path_hint: Some(&path_hint),
                },
                mneme_memory::SourceProvenance {
                    acquisition: mneme_core::Acquisition::Imported,
                    derivation: None,
                    derived_from: None,
                    media_extent: Some(mneme_core::MediaExtent::Pages { page_count }),
                    media_transform: None,
                    media_frame: None,
                    ink_inventory: None,
                    correction: None,
                },
            )
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
            records.push(draft);
            source_blobs.push(blob);
        }

        let commit_key = idempotency_key.map_or_else(
            || {
                format!(
                    "ingest-{}-{}-{}",
                    scope,
                    meta.canonical_id,
                    if pdf_bytes.is_some() { "pdf" } else { "meta" }
                )
            },
            str::to_owned,
        );

        let mut memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        let outcome = memory
            .commit(mneme_memory::Batch {
                actor: actor.to_owned(),
                scope: scope.clone(),
                idempotency_key: commit_key,
                records,
                source_blobs,
                publications: Vec::new(),
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        committed_revision = outcome.revision;
        was_mutated = true;
    }

    let mut document_id = existing_doc
        .as_ref()
        .map_or(predicted_doc_id, |doc| doc.document_id);
    if needs_document {
        let adoc_content = render_paper_asciidoc(meta, &citekey, entity_id, pdf_pin);
        let doc_key = idempotency_key.map_or_else(
            || format!("ingest-doc-{scope}-{}", meta.canonical_id),
            |k| format!("{k}-doc"),
        );
        let doc_rev = write_and_import_paper_doc(
            workspace,
            root,
            scope,
            actor,
            &doc_rel_path,
            None,
            Some(meta.title.clone()),
            &adoc_content,
            doc_key,
        )?;
        document_id = doc_rev.document_id;
        committed_revision = doc_rev.workspace_revision;
        was_mutated = true;
    } else if let (Some(existing), Some((pid, prev))) = (&existing_doc, pdf_pin)
        && let Some(updated_adoc) =
            update_existing_doc_pdf_source(workspace, root, existing, &doc_rel_path, pid, prev)?
    {
        let doc_key = idempotency_key.map_or_else(
            || {
                format!(
                    "ingest-doc-pdf-{scope}-{}-{}",
                    meta.canonical_id,
                    pid.to_hex()
                )
            },
            |k| format!("{k}-doc-pdf"),
        );
        let doc_rev = write_and_import_paper_doc(
            workspace,
            root,
            scope,
            actor,
            &doc_rel_path,
            Some(existing.document_id),
            None,
            &updated_adoc,
            doc_key,
        )?;
        document_id = doc_rev.document_id;
        committed_revision = doc_rev.workspace_revision;
        was_mutated = true;
    }

    let disposition = if was_mutated {
        IngestDisposition::Committed
    } else {
        IngestDisposition::Replayed
    };
    Ok(build_receipt(
        meta,
        &citekey,
        entity_id,
        metadata_source_id,
        pdf_pin,
        document_id,
        &doc_rel_path,
        committed_revision,
        disposition,
    ))
}

#[allow(clippy::too_many_arguments)]
fn write_and_import_paper_doc(
    workspace: &mut mneme_store::Workspace,
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    actor: &str,
    doc_rel_path: &str,
    document_id: Option<mneme_core::RecordId>,
    title: Option<String>,
    adoc_content: &str,
    idempotency_key: String,
) -> Result<mneme_doc::DocumentRevision, crate::CliError> {
    let working_file = root.join("working").join(doc_rel_path);
    if let Some(parent) = working_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| crate::CliError::Message(format!("create working dir: {error}")))?;
    }
    std::fs::write(&working_file, adoc_content.as_bytes()).map_err(|error| {
        crate::CliError::Message(format!("write {}: {error}", working_file.display()))
    })?;
    let base_revision = workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let request = mneme_doc::ImportRequest {
        actor: actor.to_owned(),
        scope: scope.clone(),
        base_revision,
        idempotency_key,
        document_id,
        path: doc_rel_path.to_owned(),
        title,
        policy: crate::documentcmd::import_policy(),
        render_config: crate::documentcmd::render_config(),
    };
    mneme_doc::Documents::new(workspace)
        .import_working_file(request)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn update_existing_doc_pdf_source(
    workspace: &mneme_store::Workspace,
    root: &std::path::Path,
    existing: &ExistingPaperDocument,
    doc_rel_path: &str,
    pdf_id: mneme_core::RecordId,
    pdf_rev: mneme_core::RevisionId,
) -> Result<Option<String>, crate::CliError> {
    let current_text = read_existing_doc_text(workspace, root, existing, doc_rel_path)?;
    Ok(upsert_pdf_source_attribute(&current_text, pdf_id, pdf_rev))
}

fn read_existing_doc_text(
    workspace: &mneme_store::Workspace,
    root: &std::path::Path,
    existing: &ExistingPaperDocument,
    doc_rel_path: &str,
) -> Result<String, crate::CliError> {
    if let Some(src_id) = existing.source_revision_id
        && let Some(src_rec) = lookup_record(workspace, src_id)?
        && let Some(content_val) = src_rec.payload.get("content")
        && let Ok(mneme_core::SourceContent::Retained(retained)) =
            mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root())
    {
        let bytes = mneme_store::payload::read(workspace.root(), retained.digest())
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        return String::from_utf8(bytes)
            .map_err(|error| crate::CliError::Message(error.to_string()));
    }
    let working_file = root.join("working").join(doc_rel_path);
    std::fs::read_to_string(&working_file).map_err(|error| {
        crate::CliError::Message(format!("read {}: {error}", working_file.display()))
    })
}

fn upsert_pdf_source_attribute(
    adoc: &str,
    pdf_id: mneme_core::RecordId,
    pdf_rev: mneme_core::RevisionId,
) -> Option<String> {
    let target_line = format!(
        ":pdf-source: mneme-pages:{}/{}",
        pdf_id.to_hex(),
        pdf_rev.to_hex()
    );
    let mut lines: Vec<String> = adoc.lines().map(str::to_owned).collect();
    if lines.iter().any(|line| line.trim() == target_line) {
        return None;
    }
    if let Some(existing_line) = lines
        .iter_mut()
        .find(|line| line.trim_start().starts_with(":pdf-source:"))
    {
        *existing_line = target_line;
    } else if let Some(source_url_idx) = lines
        .iter()
        .position(|line| line.trim_start().starts_with(":source-url:"))
    {
        lines.insert(source_url_idx.saturating_add(1), target_line);
    } else if let Some(blank_idx) = lines.iter().position(|line| line.trim().is_empty()) {
        lines.insert(blank_idx, target_line);
    } else {
        lines.push(target_line);
    }
    let mut updated = lines.join("\n");
    updated.push('\n');
    Some(updated)
}

fn lookup_record(
    workspace: &mneme_store::Workspace,
    record_id: mneme_core::RecordId,
) -> Result<Option<mneme_core::RecordEnvelope>, crate::CliError> {
    match workspace.current_record(record_id) {
        Ok(record) => Ok(record),
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => Ok(None),
        Err(error) => Err(crate::CliError::Message(error.to_string())),
    }
}

struct ExistingPaperDocument {
    document_id: mneme_core::RecordId,
    path: Option<String>,
    source_revision_id: Option<mneme_core::RecordId>,
}

fn find_document_for_entity_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    entity_id: mneme_core::RecordId,
) -> Result<Option<ExistingPaperDocument>, crate::CliError> {
    let mut after = None;
    loop {
        let page = workspace
            .query_documents(&mneme_store::DocumentQuery {
                scope: Some(scope.clone()),
                path: None,
                after,
                limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        for doc in &page.items {
            let Some(record) = lookup_record(workspace, doc.record_id)? else {
                continue;
            };
            if document_entity_ref(&record) == Some(entity_id) {
                return Ok(Some(ExistingPaperDocument {
                    document_id: doc.record_id,
                    path: doc.path.clone(),
                    source_revision_id: doc.source_revision_id,
                }));
            }
        }
        if !page.has_more {
            break;
        }
        after = page.next_after;
    }
    Ok(None)
}

fn document_entity_ref(record: &mneme_core::RecordEnvelope) -> Option<mneme_core::RecordId> {
    let value = record.payload.get("entity")?;
    let outer = value.as_record()?;
    if outer.label().as_symbol().map(mneme_core::Symbol::as_str) != Some("local-ref") {
        return None;
    }
    let id_rec = outer.fields().first()?.as_record()?;
    if id_rec.label().as_symbol().map(mneme_core::Symbol::as_str) != Some("record-id") {
        return None;
    }
    let hex = id_rec.fields().first()?.as_string()?;
    mneme_core::RecordId::from_hex(hex).ok()
}

struct ExistingPaperEntity {
    record_id: mneme_core::RecordId,
    citekey: String,
    paper_key: String,
    external_ids: Vec<String>,
}

fn query_paper_entities(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<(Vec<ExistingPaperEntity>, BTreeSet<String>), crate::CliError> {
    let mut papers = Vec::new();
    let mut citekeys = BTreeSet::new();
    let mut query = mneme_store::EntityQuery {
        scope: Some(scope.clone()),
        entity_type: Some("paper".to_owned()),
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    loop {
        let page = workspace
            .query_entities(&query)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        for row in &page.items {
            let Some(record) = lookup_record(workspace, row.record_id)? else {
                continue;
            };
            record_paper_entity(&mut papers, &mut citekeys, &record, scope);
        }
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok((papers, citekeys))
}

fn property_string<'a>(
    props: &'a BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
) -> Option<&'a str> {
    let key = mneme_core::Value::symbol(name);
    props.get(&key).and_then(mneme_core::Value::as_string)
}

fn property_sequence<'a>(
    props: &'a BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
) -> Option<&'a [mneme_core::Value]> {
    let key = mneme_core::Value::symbol(name);
    props.get(&key).and_then(mneme_core::Value::as_sequence)
}

fn paper_entity_ids(props: &BTreeMap<mneme_core::Value, mneme_core::Value>) -> Vec<String> {
    let mut ext_ids = Vec::new();
    if let Some(ext) = property_string(props, "external-id") {
        push_unique_id(&mut ext_ids, ext);
    }
    if let Some(seq) = property_sequence(props, "external-ids") {
        for item in seq {
            if let Some(s) = item.as_string() {
                push_unique_id(&mut ext_ids, s);
            }
        }
    }
    ext_ids
}

fn paper_entity_labels(
    props: &BTreeMap<mneme_core::Value, mneme_core::Value>,
    scope: &mneme_core::ScopeId,
    ext_ids: &[String],
) -> (String, String) {
    let citekey = property_string(props, "citekey").unwrap_or("").to_owned();
    let paper_key = property_string(props, "paper-key")
        .map(str::to_owned)
        .or_else(|| {
            ext_ids
                .first()
                .map(|ext| format!("mneme-paper-v1:{scope}:{ext}"))
        })
        .unwrap_or_default();
    (citekey, paper_key)
}

fn paper_entity_from_record(
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Option<ExistingPaperEntity> {
    let props = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)?;
    let ext_ids = paper_entity_ids(props);
    let (citekey, paper_key) = paper_entity_labels(props, scope, &ext_ids);
    Some(ExistingPaperEntity {
        record_id: record.record_id,
        citekey,
        paper_key,
        external_ids: ext_ids,
    })
}

/// Record the paper entity a stored record projects, when it projects one.
fn record_paper_entity(
    papers: &mut Vec<ExistingPaperEntity>,
    citekeys: &mut BTreeSet<String>,
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) {
    let Some(paper) = paper_entity_from_record(record, scope) else {
        return;
    };
    if !paper.citekey.is_empty() {
        citekeys.insert(paper.citekey.clone());
    }
    papers.push(paper);
}

fn push_unique_id(ids: &mut Vec<String>, value: &str) {
    if !ids.iter().any(|existing| existing == value) {
        ids.push(value.to_owned());
    }
}

fn collect_external_ids(meta: &metadata::Paper) -> Vec<String> {
    let mut ids = vec![meta.canonical_id.clone()];
    if let Some(arxiv) = &meta.arxiv_id {
        let tagged = format!("arxiv:{arxiv}");
        if !ids.contains(&tagged) {
            ids.push(tagged);
        }
    }
    if let Some(doi) = &meta.doi {
        let tagged = format!("doi:{doi}");
        if !ids.contains(&tagged) {
            ids.push(tagged);
        }
    }
    ids
}

fn find_existing_paper(
    existing: &[ExistingPaperEntity],
    candidates: &[String],
) -> Option<(mneme_core::RecordId, String, String)> {
    for entry in existing {
        if entry
            .external_ids
            .iter()
            .any(|ext| candidates.contains(ext))
        {
            return Some((
                entry.record_id,
                entry.citekey.clone(),
                entry.paper_key.clone(),
            ));
        }
    }
    None
}

fn disambiguate_citekey(base: &str, used: &BTreeSet<String>) -> String {
    if !used.contains(base) {
        return base.to_owned();
    }
    for suffix in 'b'..='z' {
        let candidate = format!("{base}_{suffix}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    let mut counter = 2_u32;
    loop {
        let candidate = format!("{base}_{counter}");
        if !used.contains(&candidate) {
            return candidate;
        }
        counter = counter.saturating_add(1);
    }
}

fn build_paper_entity_draft(
    entity_id: mneme_core::RecordId,
    entity_rev: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    meta: &metadata::Paper,
    citekey: &str,
    paper_key: &str,
) -> mneme_store::RecordDraft {
    let mut ext_ids = collect_external_ids(meta);
    ext_ids.push(format!("citekey:{citekey}"));

    let mut prop_entries: BTreeMap<mneme_core::Symbol, mneme_core::Value> = BTreeMap::new();
    prop_entries.insert(
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(meta.canonical_id.clone()),
    );
    prop_entries.insert(
        mneme_core::Symbol::from("external-ids"),
        mneme_core::Value::sequence(ext_ids.into_iter().map(mneme_core::Value::string).collect()),
    );
    prop_entries.insert(
        mneme_core::Symbol::from("citekey"),
        mneme_core::Value::string(citekey.to_owned()),
    );
    prop_entries.insert(
        mneme_core::Symbol::from("paper-key"),
        mneme_core::Value::string(paper_key.to_owned()),
    );
    prop_entries.insert(
        mneme_core::Symbol::from("authors"),
        mneme_core::Value::sequence(
            meta.authors
                .iter()
                .cloned()
                .map(mneme_core::Value::string)
                .collect(),
        ),
    );
    if let Some(published) = &meta.published_date {
        prop_entries.insert(
            mneme_core::Symbol::from("published"),
            mneme_core::Value::string(published.clone()),
        );
    }
    prop_entries.insert(
        mneme_core::Symbol::from("source-url"),
        mneme_core::Value::string(meta.source_url.clone()),
    );

    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("paper"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(meta.title.clone()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary(prop_entries),
        ),
    ]);

    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: entity_rev,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn serialize_metadata_provenance(
    meta: &metadata::Paper,
    citekey: &str,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<u8>, crate::CliError> {
    let doc = serde_json::json!({
        "schema": "mneme.bibliographic-ingest.v1",
        "scope": scope.to_string(),
        "canonical_id": meta.canonical_id,
        "citekey": citekey,
        "arxiv_id": meta.arxiv_id,
        "doi": meta.doi,
        "title": meta.title,
        "authors": meta.authors,
        "published_date": meta.published_date,
        "published_year": meta.published_year,
        "abstract": meta.abstract_text,
        "source_url": meta.source_url,
        "pdf_url": meta.pdf_url,
    });
    serde_json::to_vec_pretty(&doc).map_err(|error| crate::CliError::Message(error.to_string()))
}

fn render_paper_asciidoc(
    meta: &metadata::Paper,
    citekey: &str,
    entity_id: mneme_core::RecordId,
    pdf_pin: Option<(mneme_core::RecordId, mneme_core::RevisionId)>,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("= {}\n", meta.title));
    out.push_str(&format!(":entity-id: {}\n", entity_id.to_hex()));
    out.push_str(&format!(":citekey: {citekey}\n"));
    if let Some(arxiv) = &meta.arxiv_id {
        out.push_str(&format!(":arxiv-id: {arxiv}\n"));
    }
    if let Some(doi) = &meta.doi {
        out.push_str(&format!(":doi: {doi}\n"));
    }
    if !meta.authors.is_empty() {
        out.push_str(&format!(":author: {}\n", meta.authors.join(", ")));
    }
    if let Some(published) = &meta.published_date {
        out.push_str(&format!(":published: {published}\n"));
    }
    out.push_str(&format!(":source-url: {}\n", meta.source_url));
    if let Some((pdf_id, pdf_rev)) = pdf_pin {
        out.push_str(&format!(
            ":pdf-source: mneme-pages:{}/{}\n",
            pdf_id.to_hex(),
            pdf_rev.to_hex()
        ));
    }
    out.push('\n');
    if let Some(abs) = &meta.abstract_text {
        out.push_str("== Abstract\n\n");
        out.push_str(abs);
        out.push('\n');
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IngestDisposition {
    DryRun,
    Committed,
    Replayed,
}

#[allow(clippy::too_many_arguments)]
fn build_receipt(
    meta: &metadata::Paper,
    citekey: &str,
    entity_id: mneme_core::RecordId,
    metadata_source_id: mneme_core::RecordId,
    pdf_pin: Option<(mneme_core::RecordId, mneme_core::RevisionId)>,
    document_id: mneme_core::RecordId,
    document_path: &str,
    workspace_revision: mneme_core::WorkspaceRevisionId,
    disposition: IngestDisposition,
) -> serde_json::Value {
    let is_committed = disposition == IngestDisposition::Committed;
    let is_dry_run = disposition == IngestDisposition::DryRun;
    let was_replayed = disposition == IngestDisposition::Replayed;
    serde_json::json!({
        "schema": "mneme.ingest.receipt.v1",
        "committed": is_committed,
        "dry_run": is_dry_run,
        "replayed": was_replayed,
        "workspace_revision": workspace_revision.to_hex(),
        "canonical_id": meta.canonical_id,
        "citekey": citekey,
        "entity_id": entity_id.to_hex(),
        "metadata_source_id": metadata_source_id.to_hex(),
        "pdf_source_id": pdf_pin.map(|(id, _)| id.to_hex()),
        "pdf_source_revision": pdf_pin.map(|(_, rev)| rev.to_hex()),
        "document_id": document_id.to_hex(),
        "document_path": document_path,
        "metadata": {
            "title": meta.title,
            "authors": meta.authors,
            "published_date": meta.published_date,
            "published_year": meta.published_year,
            "arxiv_id": meta.arxiv_id,
            "doi": meta.doi,
            "source_url": meta.source_url,
            "pdf_url": meta.pdf_url,
        }
    })
}

fn deterministic_record_id(seed: &str) -> mneme_core::RecordId {
    let digest = sha2::Sha256::digest(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn deterministic_revision_id(seed: &str) -> mneme_core::RevisionId {
    let digest = sha2::Sha256::digest(seed.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>http://arxiv.org/abs/2611.18859v1</id>
    <published>2026-11-24T18:00:00Z</published>
    <title>Memo: Deterministic Recall</title>
    <summary>Deterministic memory architecture.</summary>
    <author><name>Alice Quek</name></author>
    <link title="pdf" href="https://arxiv.org/pdf/2611.18859v1" rel="related" type="application/pdf"/>
  </entry>
</feed>"#;

    #[test]
    fn ingest_commits_and_replays_idempotently() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut workspace = mneme_store::Workspace::create(dir.path(), crate::workspace_config())
            .map_err(|e| e.to_string())?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "papers")
            .map_err(|e| e.to_owned())?;

        let id = crate::ingestcmd::identifier::parse_arxiv_id("2611.18859")?;
        let meta = crate::ingestcmd::metadata::parse_arxiv_atom(TEST_ATOM, &id, None)?;

        let mut transport = crate::ingestcmd::transport::Mock::new();
        transport.insert_ok(
            "https://arxiv.org/pdf/2611.18859v1",
            b"%PDF-1.4\n%test-pdf\n".to_vec(),
        );

        let first = ingest_with_transport(
            &mut workspace,
            dir.path(),
            &scope,
            "local-operator",
            None,
            &meta,
            PdfMode::Retain(&transport),
            ExecutionMode::Commit,
        )
        .map_err(|e| e.to_string())?;

        assert_eq!(first["committed"], true);
        assert_eq!(first["replayed"], false);
        assert_eq!(first["citekey"], "quek2026memo");
        assert!(first["pdf_source_id"].as_str().is_some());

        let second = ingest_with_transport(
            &mut workspace,
            dir.path(),
            &scope,
            "local-operator",
            None,
            &meta,
            PdfMode::Retain(&transport),
            ExecutionMode::Commit,
        )
        .map_err(|e| e.to_string())?;

        assert_eq!(second["committed"], false);
        assert_eq!(second["replayed"], true);
        assert_eq!(second["entity_id"], first["entity_id"]);
        assert_eq!(second["document_id"], first["document_id"]);
        assert_eq!(second["pdf_source_id"], first["pdf_source_id"]);

        Ok(())
    }

    #[test]
    fn refuses_non_pdf_payload_when_retaining_pdf() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut workspace = mneme_store::Workspace::create(dir.path(), crate::workspace_config())
            .map_err(|e| e.to_string())?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "papers")
            .map_err(|e| e.to_owned())?;

        let id = crate::ingestcmd::identifier::parse_arxiv_id("2611.18859")?;
        let meta = crate::ingestcmd::metadata::parse_arxiv_atom(TEST_ATOM, &id, None)?;

        let mut transport = crate::ingestcmd::transport::Mock::new();
        transport.insert_ok(
            "https://arxiv.org/pdf/2611.18859v1",
            b"<html>Not a PDF</html>".to_vec(),
        );

        let err = ingest_with_transport(
            &mut workspace,
            dir.path(),
            &scope,
            "local-operator",
            None,
            &meta,
            PdfMode::Retain(&transport),
            ExecutionMode::Commit,
        );
        assert!(err.is_err());
        Ok(())
    }
}
