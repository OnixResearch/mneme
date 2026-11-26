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

use identifier::{PaperIdentifier, parse_arxiv_id, parse_doi};
use metadata::{EndpointOverrides, PaperMetadata, fetch_metadata};
use transport::{CurlTransport, HttpTransport, MAX_PDF_BYTES};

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
    /// Optional conversion target (`adoc` is always created; `epub`/`both` require #88).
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
    if matches!(
        args.convert,
        Some(ConvertTarget::Epub | ConvertTarget::Both)
    ) {
        return Err(crate::CliError::Message(
            "--convert epub/both is not yet supported (pending #88)".to_owned(),
        ));
    }

    let id = parse_selector(&args.selector).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    if args.actor.trim().is_empty() {
        return Err(crate::CliError::Message(
            "--actor must not be empty".to_owned(),
        ));
    }

    let overrides = EndpointOverrides {
        arxiv_api_base: args.arxiv_api_base,
        doi_api_base: args.doi_api_base,
        arxiv_pdf_base: args.arxiv_pdf_base,
    };

    let transport = CurlTransport;
    let meta = fetch_metadata(&transport, &id, &overrides).map_err(crate::CliError::Message)?;
    let mut workspace = crate::open_workspace(&args.root)?;

    let receipt = ingest_with_transport(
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

fn parse_selector(selector: &IdentifierSelector) -> Result<PaperIdentifier, String> {
    match (&selector.arxiv, &selector.doi) {
        (Some(raw), None) => parse_arxiv_id(raw),
        (None, Some(raw)) => parse_doi(raw),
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
    meta: &PaperMetadata,
    pdf_mode: PdfMode<'_>,
    execution_mode: ExecutionMode,
) -> Result<serde_json::Value, crate::CliError> {
    let snapshot = workspace
        .snapshot()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let existing_ids: BTreeSet<mneme_core::RecordId> = snapshot
        .records
        .iter()
        .map(|record| record.record_id)
        .collect();

    let (existing_entity, used_citekeys) = scan_paper_entities(&snapshot.records, scope);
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
    let existing_doc_id = find_document_for_entity(&snapshot.records, scope, entity_id);
    let predicted_doc_id = deterministic_record_id(&format!("{paper_key}:document"));

    let needs_entity = !existing_ids.contains(&entity_id);
    let needs_metadata_source = !existing_ids.contains(&metadata_source_id);
    let needs_pdf_source =
        matches!(pdf_mode, PdfMode::Retain(_)) && !existing_ids.contains(&pdf_source_id);
    let needs_document = existing_doc_id.is_none();

    let pdf_bytes = match (pdf_mode, needs_pdf_source) {
        (PdfMode::Retain(transport), true) => {
            let pdf_url = meta.pdf_url.as_deref().ok_or_else(|| {
                crate::CliError::Message(format!(
                    "no open-access PDF URL available for {}",
                    meta.canonical_id
                ))
            })?;
            let bytes = transport
                .get(pdf_url, "application/pdf", MAX_PDF_BYTES)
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

    let doc_rel_path = format!("papers/{citekey}.adoc");

    if execution_mode == ExecutionMode::DryRun {
        return Ok(build_receipt(
            meta,
            &citekey,
            entity_id,
            metadata_source_id,
            if matches!(pdf_mode, PdfMode::Retain(_)) {
                Some(pdf_source_id)
            } else {
                None
            },
            existing_doc_id.unwrap_or(predicted_doc_id),
            &doc_rel_path,
            snapshot.revision,
            IngestDisposition::DryRun,
        ));
    }

    let mut committed_revision = snapshot.revision;
    let mut mutated = false;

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
        mutated = true;
    }

    let mut document_id = existing_doc_id.unwrap_or(predicted_doc_id);
    if needs_document {
        let working_file = root.join("working").join(&doc_rel_path);
        if let Some(parent) = working_file.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                crate::CliError::Message(format!("create working dir: {error}"))
            })?;
        }
        let adoc_content = render_paper_asciidoc(
            meta,
            &citekey,
            entity_id,
            if existing_ids.contains(&pdf_source_id) || pdf_bytes.is_some() {
                Some((pdf_source_id, pdf_source_rev))
            } else {
                None
            },
        );
        std::fs::write(&working_file, adoc_content.as_bytes()).map_err(|error| {
            crate::CliError::Message(format!("write {}: {error}", working_file.display()))
        })?;

        let doc_key = idempotency_key.map_or_else(
            || format!("ingest-doc-{scope}-{}", meta.canonical_id),
            |k| format!("{k}-doc"),
        );
        let base_revision = workspace
            .current_revision()
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let request = mneme_doc::ImportRequest {
            actor: actor.to_owned(),
            scope: scope.clone(),
            base_revision,
            idempotency_key: doc_key,
            document_id: None,
            path: doc_rel_path.clone(),
            title: Some(meta.title.clone()),
            policy: crate::documentcmd::import_policy(),
            render_config: crate::documentcmd::render_config(),
        };
        let doc_rev = mneme_doc::Documents::new(workspace)
            .import_working_file(request)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        document_id = doc_rev.document_id;
        committed_revision = doc_rev.workspace_revision;
        mutated = true;
    }

    let has_pdf = existing_ids.contains(&pdf_source_id) || pdf_bytes.is_some();
    let disposition = if mutated {
        IngestDisposition::Committed
    } else {
        IngestDisposition::Replayed
    };
    Ok(build_receipt(
        meta,
        &citekey,
        entity_id,
        metadata_source_id,
        if has_pdf { Some(pdf_source_id) } else { None },
        document_id,
        &doc_rel_path,
        committed_revision,
        disposition,
    ))
}

fn find_document_for_entity(
    records: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    entity_id: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    for record in records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Document {
            continue;
        }
        let Some(value) = record.payload.get("entity") else {
            continue;
        };
        let Some(outer) = value.as_record() else {
            continue;
        };
        if outer.label().as_symbol().map(mneme_core::Symbol::as_str) != Some("local-ref") {
            continue;
        }
        let Some(id_rec) = outer
            .fields()
            .first()
            .and_then(mneme_core::Value::as_record)
        else {
            continue;
        };
        if id_rec.label().as_symbol().map(mneme_core::Symbol::as_str) != Some("record-id") {
            continue;
        }
        let Some(hex) = id_rec
            .fields()
            .first()
            .and_then(mneme_core::Value::as_string)
        else {
            continue;
        };
        if mneme_core::RecordId::from_hex(hex).ok() == Some(entity_id) {
            return Some(record.record_id);
        }
    }
    None
}

struct ExistingPaperEntity {
    record_id: mneme_core::RecordId,
    citekey: String,
    paper_key: String,
    external_ids: Vec<String>,
}

fn scan_paper_entities(
    records: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
) -> (Vec<ExistingPaperEntity>, BTreeSet<String>) {
    let mut papers = Vec::new();
    let mut citekeys = BTreeSet::new();

    for record in records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Entity {
            continue;
        }
        let Some(props) = record
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
        else {
            continue;
        };

        let props_key = |name: &str| mneme_core::Value::symbol(name);
        let mut ext_ids = Vec::new();
        if let Some(ext) = props
            .get(&props_key("external-id"))
            .and_then(mneme_core::Value::as_string)
        {
            ext_ids.push(ext.to_owned());
        }
        if let Some(seq) = props
            .get(&props_key("external-ids"))
            .and_then(mneme_core::Value::as_sequence)
        {
            for item in seq {
                if let Some(s) = item.as_string()
                    && !ext_ids.iter().any(|existing| existing == s)
                {
                    ext_ids.push(s.to_owned());
                }
            }
        }

        let citekey = props
            .get(&props_key("citekey"))
            .and_then(mneme_core::Value::as_string)
            .unwrap_or("")
            .to_owned();
        if !citekey.is_empty() {
            citekeys.insert(citekey.clone());
        }

        let paper_key = props
            .get(&props_key("paper-key"))
            .and_then(mneme_core::Value::as_string)
            .map(str::to_owned)
            .or_else(|| {
                ext_ids
                    .first()
                    .map(|ext| format!("mneme-paper-v1:{scope}:{ext}"))
            })
            .unwrap_or_default();

        papers.push(ExistingPaperEntity {
            record_id: record.record_id,
            citekey,
            paper_key,
            external_ids: ext_ids,
        });
    }

    (papers, citekeys)
}

fn collect_external_ids(meta: &PaperMetadata) -> Vec<String> {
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
    meta: &PaperMetadata,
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
    meta: &PaperMetadata,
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
    meta: &PaperMetadata,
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
    meta: &PaperMetadata,
    citekey: &str,
    entity_id: mneme_core::RecordId,
    metadata_source_id: mneme_core::RecordId,
    pdf_source_id: Option<mneme_core::RecordId>,
    document_id: mneme_core::RecordId,
    document_path: &str,
    workspace_revision: mneme_core::WorkspaceRevisionId,
    disposition: IngestDisposition,
) -> serde_json::Value {
    let committed = disposition == IngestDisposition::Committed;
    let dry_run = disposition == IngestDisposition::DryRun;
    let replayed = disposition == IngestDisposition::Replayed;
    serde_json::json!({
        "schema": "mneme.ingest.receipt.v1",
        "committed": committed,
        "dry_run": dry_run,
        "replayed": replayed,
        "workspace_revision": workspace_revision.to_hex(),
        "canonical_id": meta.canonical_id,
        "citekey": citekey,
        "entity_id": entity_id.to_hex(),
        "metadata_source_id": metadata_source_id.to_hex(),
        "pdf_source_id": pdf_source_id.map(|id| id.to_hex()),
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
    use crate::ingestcmd::identifier::parse_arxiv_id;
    use crate::ingestcmd::metadata::parse_arxiv_atom;
    use crate::ingestcmd::transport::MockTransport;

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

        let id = parse_arxiv_id("2611.18859")?;
        let meta = parse_arxiv_atom(TEST_ATOM, &id, None)?;

        let mut transport = MockTransport::new();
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

        let id = parse_arxiv_id("2611.18859")?;
        let meta = parse_arxiv_atom(TEST_ATOM, &id, None)?;

        let mut transport = MockTransport::new();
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
