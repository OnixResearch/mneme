//! Identifier-driven bibliographic ingestion (`mneme ingest --arxiv / --doi`).
//!
//! Resolves canonical bibliographic metadata from explicit operator-invoked
//! commands (never during preview or recall), generates a deterministic
//! citation key (`citekey`), and commits idempotent `Entity`, `SourceRevision`,
//! and source-first AsciiDoc `Document` records with immutable provenance.

pub(crate) mod identifier;
pub(crate) mod metadata;
pub(crate) mod transport;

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
    let invocation = prepare_invocation(args)?;
    let mut receipt = execute_ingest(&invocation)?;
    if let Some(target) = invocation.convert {
        apply_conversion(&invocation, target, &mut receipt)?;
    }
    crate::print_json(&receipt)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// One validated ingest invocation after metadata resolution.
struct IngestInvocation {
    root: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    actor: String,
    idempotency_key: Option<String>,
    retain_pdf: bool,
    convert: Option<ConvertTarget>,
    dry_run: bool,
    meta: metadata::Paper,
}

fn prepare_invocation(mut args: IngestArgs) -> Result<IngestInvocation, crate::CliError> {
    let id = parse_selector(&args.selector).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    ensure_actor_present(&args.actor)?;
    let overrides = take_overrides(&mut args);
    let transport = transport::Curl;
    let meta = metadata::fetch(&transport, &id, &overrides).map_err(crate::CliError::Message)?;
    Ok(invocation_from_args(args, scope, meta))
}

fn take_overrides(args: &mut IngestArgs) -> metadata::EndpointOverrides {
    metadata::EndpointOverrides {
        arxiv_api_base: args.arxiv_api_base.take(),
        doi_api_base: args.doi_api_base.take(),
        arxiv_pdf_base: args.arxiv_pdf_base.take(),
    }
}

fn ensure_actor_present(actor: &str) -> Result<(), crate::CliError> {
    if actor.trim().is_empty() {
        return Err(crate::CliError::Message(
            "--actor must not be empty".to_owned(),
        ));
    }
    Ok(())
}

fn invocation_from_args(
    args: IngestArgs,
    scope: mneme_core::ScopeId,
    meta: metadata::Paper,
) -> IngestInvocation {
    IngestInvocation {
        root: args.root,
        scope,
        actor: args.actor,
        idempotency_key: args.idempotency_key,
        retain_pdf: args.retain_pdf,
        convert: args.convert,
        dry_run: args.dry_run,
        meta,
    }
}

fn execute_ingest(invocation: &IngestInvocation) -> Result<serde_json::Value, crate::CliError> {
    let transport = transport::Curl;
    let mut workspace = open_ingest_workspace(&invocation.root, invocation.dry_run)?;
    let inputs = IngestInputs {
        root: &invocation.root,
        scope: &invocation.scope,
        actor: invocation.actor.trim(),
        idempotency_key: invocation.idempotency_key.as_deref(),
        meta: &invocation.meta,
        pdf_mode: pdf_mode(invocation.retain_pdf, &transport),
        execution_mode: execution_mode(invocation.dry_run),
    };
    let receipt = ingest_with_transport(&mut workspace, inputs)?;
    drop(workspace);
    Ok(receipt)
}

fn open_ingest_workspace(
    root: &std::path::Path,
    dry_run: bool,
) -> Result<mneme_store::Workspace, crate::CliError> {
    if dry_run {
        mneme_store::Workspace::open_read_only(root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))
    } else {
        crate::open_workspace(root)
    }
}

fn pdf_mode(retain_pdf: bool, transport: &dyn HttpTransport) -> PdfMode<'_> {
    if retain_pdf {
        PdfMode::Retain(transport)
    } else {
        PdfMode::MetadataOnly
    }
}

fn execution_mode(dry_run: bool) -> ExecutionMode {
    if dry_run {
        ExecutionMode::DryRun
    } else {
        ExecutionMode::Commit
    }
}

/// Immutable inputs shared by every ingest phase after the workspace opens.
struct IngestInputs<'a> {
    root: &'a std::path::Path,
    scope: &'a mneme_core::ScopeId,
    actor: &'a str,
    idempotency_key: Option<&'a str>,
    meta: &'a metadata::Paper,
    pdf_mode: PdfMode<'a>,
    execution_mode: ExecutionMode,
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

fn ingest_with_transport(
    workspace: &mut mneme_store::Workspace,
    inputs: IngestInputs<'_>,
) -> Result<serde_json::Value, crate::CliError> {
    let run = prepare_paper_run(workspace, &inputs)?;
    let pdf = acquire_pdf(inputs.meta, inputs.pdf_mode, &run.existing, &run.ids)?;
    if inputs.execution_mode == ExecutionMode::DryRun {
        return Ok(dry_run_receipt(&inputs, &run, &pdf));
    }
    let mut commit = CommitState::new(run.base_revision);
    commit_sources(workspace, &inputs, &run, &pdf, &mut commit)?;
    let document_id = commit_document(workspace, &inputs, &run, &pdf, &mut commit)?;
    Ok(final_receipt(&inputs, &run, &pdf, document_id, &commit))
}

/// Resolved paper identity and stored state for one ingest attempt.
struct PaperRun<'a> {
    meta: &'a metadata::Paper,
    base_revision: mneme_core::WorkspaceRevisionId,
    identity: PaperIdentity,
    ids: PaperIds,
    existing: ExistingPaperState,
    document_path: String,
}

fn prepare_paper_run<'a>(
    workspace: &mneme_store::Workspace,
    inputs: &IngestInputs<'a>,
) -> Result<PaperRun<'a>, crate::CliError> {
    let base_revision = current_workspace_revision(workspace)?;
    let identity = resolve_paper_identity(workspace, inputs.scope, inputs.meta)?;
    let ids = paper_ids(&identity.paper_key);
    let existing = load_existing_paper(workspace, inputs.scope, &identity, &ids)?;
    let document_path = document_rel_path(&existing, &identity.citekey);
    Ok(PaperRun {
        meta: inputs.meta,
        base_revision,
        identity,
        ids,
        existing,
        document_path,
    })
}

fn current_workspace_revision(
    workspace: &mneme_store::Workspace,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    workspace
        .current_revision()
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn document_rel_path(existing: &ExistingPaperState, citekey: &str) -> String {
    existing
        .document
        .as_ref()
        .and_then(|document| document.path.clone())
        .unwrap_or_else(|| format!("papers/{citekey}.adoc"))
}

struct PaperIdentity {
    entity_id: mneme_core::RecordId,
    citekey: String,
    paper_key: String,
}

struct PaperIds {
    entity_rev: mneme_core::RevisionId,
    metadata_source_id: mneme_core::RecordId,
    metadata_source_rev: mneme_core::RevisionId,
    pdf_source_id: mneme_core::RecordId,
    pdf_source_rev: mneme_core::RevisionId,
    predicted_document_id: mneme_core::RecordId,
}

fn paper_ids(paper_key: &str) -> PaperIds {
    PaperIds {
        entity_rev: deterministic_revision_id(&format!("{paper_key}:entity-rev-1")),
        metadata_source_id: deterministic_record_id(&format!("{paper_key}:metadata-source")),
        metadata_source_rev: deterministic_revision_id(&format!(
            "{paper_key}:metadata-source-rev-1"
        )),
        pdf_source_id: deterministic_record_id(&format!("{paper_key}:pdf-source")),
        pdf_source_rev: deterministic_revision_id(&format!("{paper_key}:pdf-source-rev-1")),
        predicted_document_id: deterministic_record_id(&format!("{paper_key}:document")),
    }
}

fn resolve_paper_identity(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    meta: &metadata::Paper,
) -> Result<PaperIdentity, crate::CliError> {
    let (papers, used_citekeys) = query_paper_entities(workspace, scope)?;
    if let Some(identity) = find_existing_paper(&papers, &collect_external_ids(meta)) {
        return Ok(identity);
    }
    Ok(new_paper_identity(scope, meta, &used_citekeys))
}

fn new_paper_identity(
    scope: &mneme_core::ScopeId,
    meta: &metadata::Paper,
    used_citekeys: &std::collections::BTreeSet<String>,
) -> PaperIdentity {
    let citekey = disambiguate_citekey(&meta.citekey, used_citekeys);
    let paper_key = format!("mneme-paper-v1:{scope}:{}", meta.canonical_id);
    let entity_id = deterministic_record_id(&format!("{paper_key}:entity"));
    PaperIdentity {
        entity_id,
        citekey,
        paper_key,
    }
}

fn find_existing_paper(
    existing: &[ExistingPaperEntity],
    candidates: &[String],
) -> Option<PaperIdentity> {
    for entry in existing {
        if entry
            .external_ids
            .iter()
            .any(|ext| candidates.contains(ext))
        {
            return Some(PaperIdentity {
                entity_id: entry.record_id,
                citekey: entry.citekey.clone(),
                paper_key: entry.paper_key.clone(),
            });
        }
    }
    None
}

struct ExistingPaperState {
    entity_present: bool,
    metadata_source_present: bool,
    pdf_source: Option<mneme_core::RecordEnvelope>,
    document: Option<ExistingPaperDocument>,
}

impl ExistingPaperState {
    fn pdf_source_present(&self) -> bool {
        self.pdf_source.is_some()
    }

    fn document_id(&self, predicted: mneme_core::RecordId) -> mneme_core::RecordId {
        self.document
            .as_ref()
            .map_or(predicted, |document| document.document_id)
    }
}

fn load_existing_paper(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    identity: &PaperIdentity,
    ids: &PaperIds,
) -> Result<ExistingPaperState, crate::CliError> {
    Ok(ExistingPaperState {
        entity_present: lookup_record(workspace, identity.entity_id)?.is_some(),
        metadata_source_present: lookup_record(workspace, ids.metadata_source_id)?.is_some(),
        pdf_source: lookup_record(workspace, ids.pdf_source_id)?,
        document: find_document_for_entity_indexed(workspace, scope, identity.entity_id)?,
    })
}

#[derive(Clone, Copy)]
struct PdfPin {
    id: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
}

struct PdfDownload {
    bytes: Option<Vec<u8>>,
    pin: Option<PdfPin>,
}

fn acquire_pdf(
    meta: &metadata::Paper,
    pdf_mode: PdfMode<'_>,
    existing: &ExistingPaperState,
    ids: &PaperIds,
) -> Result<PdfDownload, crate::CliError> {
    let is_needed = matches!(pdf_mode, PdfMode::Retain(_)) && !existing.pdf_source_present();
    let bytes = fetch_pdf_bytes(meta, pdf_mode, is_needed)?;
    let pin = pdf_pin(existing, ids, pdf_mode, bytes.is_some());
    Ok(PdfDownload { bytes, pin })
}

fn fetch_pdf_bytes(
    meta: &metadata::Paper,
    pdf_mode: PdfMode<'_>,
    is_needed: bool,
) -> Result<Option<Vec<u8>>, crate::CliError> {
    let (PdfMode::Retain(transport), true) = (pdf_mode, is_needed) else {
        return Ok(None);
    };
    let pdf_url = pdf_url_for(meta)?;
    let bytes = transport
        .get(transport::GetRequest {
            url: pdf_url,
            accept: "application/pdf",
            max_bytes: transport::MAX_PDF_BYTES,
        })
        .map_err(crate::CliError::Message)?;
    validate_pdf(&bytes, pdf_url)?;
    Ok(Some(bytes))
}

fn pdf_url_for(meta: &metadata::Paper) -> Result<&str, crate::CliError> {
    meta.pdf_url.as_deref().ok_or_else(|| {
        crate::CliError::Message(format!(
            "no open-access PDF URL available for {}",
            meta.canonical_id
        ))
    })
}

fn validate_pdf(bytes: &[u8], pdf_url: &str) -> Result<(), crate::CliError> {
    if bytes.starts_with(b"%PDF-") {
        return Ok(());
    }
    Err(crate::CliError::Message(format!(
        "downloaded resource from {pdf_url} is not a valid PDF (missing %PDF- header)"
    )))
}

fn pdf_pin(
    existing: &ExistingPaperState,
    ids: &PaperIds,
    pdf_mode: PdfMode<'_>,
    pdf_bytes_present: bool,
) -> Option<PdfPin> {
    if let Some(record) = &existing.pdf_source {
        return Some(PdfPin {
            id: record.record_id,
            revision: record.revision_id,
        });
    }
    if pdf_bytes_present || matches!(pdf_mode, PdfMode::Retain(_)) {
        return Some(PdfPin {
            id: ids.pdf_source_id,
            revision: ids.pdf_source_rev,
        });
    }
    None
}

fn needs_source_commit(existing: &ExistingPaperState, pdf_bytes_present: bool) -> bool {
    !existing.entity_present || !existing.metadata_source_present || pdf_bytes_present
}

struct SourceBatch {
    records: Vec<mneme_store::RecordDraft>,
    blobs: Vec<mneme_store::SourceBlobDraft>,
}

impl SourceBatch {
    fn new() -> Self {
        Self {
            records: Vec::new(),
            blobs: Vec::new(),
        }
    }

    fn push(&mut self, draft: mneme_store::RecordDraft, blob: mneme_store::SourceBlobDraft) {
        self.records.push(draft);
        self.blobs.push(blob);
    }
}

fn source_batch(
    scope: &mneme_core::ScopeId,
    run: &PaperRun<'_>,
    pdf: &PdfDownload,
) -> Result<SourceBatch, crate::CliError> {
    let mut batch = SourceBatch::new();
    if !run.existing.entity_present {
        batch
            .records
            .push(build_paper_entity_draft(entity_draft_input(scope, run)));
    }
    if !run.existing.metadata_source_present {
        push_metadata_source(scope, run, &mut batch)?;
    }
    if let Some(bytes) = pdf.bytes.as_deref() {
        push_pdf_source(scope, run, bytes, &mut batch)?;
    }
    Ok(batch)
}

fn push_metadata_source(
    scope: &mneme_core::ScopeId,
    run: &PaperRun<'_>,
    batch: &mut SourceBatch,
) -> Result<(), crate::CliError> {
    let metadata_json = serialize_metadata_provenance(run.meta, &run.identity.citekey, scope)?;
    let path_hint = format!("papers/{}/metadata.json", run.identity.citekey);
    let (draft, blob) = mneme_memory::build_source_with_provenance(
        run.ids.metadata_source_id,
        run.ids.metadata_source_rev,
        scope,
        metadata_source_options(run, &metadata_json, &path_hint),
        imported_provenance(None),
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    batch.push(draft, blob);
    Ok(())
}

fn push_pdf_source(
    scope: &mneme_core::ScopeId,
    run: &PaperRun<'_>,
    bytes: &[u8],
    batch: &mut SourceBatch,
) -> Result<(), crate::CliError> {
    let page_count =
        crate::pagescmd::convert::pdf_page_count(bytes).map_err(crate::CliError::Message)?;
    let path_hint = format!("papers/{}/paper.pdf", run.identity.citekey);
    let (draft, blob) = mneme_memory::build_source_with_provenance(
        run.ids.pdf_source_id,
        run.ids.pdf_source_rev,
        scope,
        pdf_source_options(run, bytes, &path_hint),
        imported_provenance(Some(mneme_core::MediaExtent::Pages { page_count })),
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    batch.push(draft, blob);
    Ok(())
}

fn imported_provenance(
    media_extent: Option<mneme_core::MediaExtent>,
) -> mneme_memory::SourceProvenance<'static> {
    mneme_memory::SourceProvenance {
        acquisition: mneme_core::Acquisition::Imported,
        derivation: None,
        derived_from: None,
        media_extent,
        media_transform: None,
        media_frame: None,
        ink_inventory: None,
        correction: None,
    }
}

fn metadata_source_options<'a>(
    run: &PaperRun<'_>,
    bytes: &'a [u8],
    path_hint: &'a str,
) -> mneme_memory::SourceOptions<'a> {
    mneme_memory::SourceOptions {
        bytes,
        media_type: "application/json",
        entity: Some(run.identity.entity_id),
        path_hint: Some(path_hint),
    }
}

fn pdf_source_options<'a>(
    run: &PaperRun<'_>,
    bytes: &'a [u8],
    path_hint: &'a str,
) -> mneme_memory::SourceOptions<'a> {
    mneme_memory::SourceOptions {
        bytes,
        media_type: "application/pdf",
        entity: Some(run.identity.entity_id),
        path_hint: Some(path_hint),
    }
}

fn source_commit_key(inputs: &IngestInputs<'_>, run: &PaperRun<'_>, pdf: &PdfDownload) -> String {
    let suffix = if pdf.bytes.is_some() { "pdf" } else { "meta" };
    inputs.idempotency_key.map_or_else(
        || format!("ingest-{}-{}-{suffix}", inputs.scope, run.meta.canonical_id),
        str::to_owned,
    )
}

fn commit_source_batch(
    workspace: &mut mneme_store::Workspace,
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    batch: SourceBatch,
    pdf: &PdfDownload,
) -> Result<mneme_store::CommitOutcome, crate::CliError> {
    let mut memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    memory
        .commit(mneme_memory::Batch {
            actor: inputs.actor.to_owned(),
            scope: inputs.scope.clone(),
            idempotency_key: source_commit_key(inputs, run, pdf),
            records: batch.records,
            source_blobs: batch.blobs,
            publications: Vec::new(),
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

struct CommitState {
    revision: mneme_core::WorkspaceRevisionId,
    mutated: bool,
}

impl CommitState {
    fn new(revision: mneme_core::WorkspaceRevisionId) -> Self {
        Self {
            revision,
            mutated: false,
        }
    }

    fn record(&mut self, revision: mneme_core::WorkspaceRevisionId) {
        self.revision = revision;
        self.mutated = true;
    }

    fn disposition(&self) -> IngestDisposition {
        if self.mutated {
            IngestDisposition::Committed
        } else {
            IngestDisposition::Replayed
        }
    }
}

fn commit_sources(
    workspace: &mut mneme_store::Workspace,
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    pdf: &PdfDownload,
    commit: &mut CommitState,
) -> Result<(), crate::CliError> {
    if !needs_source_commit(&run.existing, pdf.bytes.is_some()) {
        return Ok(());
    }
    let batch = source_batch(inputs.scope, run, pdf)?;
    let outcome = commit_source_batch(workspace, inputs, run, batch, pdf)?;
    commit.record(outcome.revision);
    Ok(())
}

fn commit_document(
    workspace: &mut mneme_store::Workspace,
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    pdf: &PdfDownload,
    commit: &mut CommitState,
) -> Result<mneme_core::RecordId, crate::CliError> {
    let Some(existing) = &run.existing.document else {
        return create_paper_document(workspace, inputs, run, pdf, commit);
    };
    let Some(pin) = pdf.pin else {
        return Ok(existing.document_id);
    };
    let Some(revision) = import_updated_document(workspace, inputs, run, existing, pin)? else {
        return Ok(existing.document_id);
    };
    commit.record(revision.workspace_revision);
    Ok(revision.document_id)
}

fn create_paper_document(
    workspace: &mut mneme_store::Workspace,
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    pdf: &PdfDownload,
    commit: &mut CommitState,
) -> Result<mneme_core::RecordId, crate::CliError> {
    let adoc_content = render_paper_asciidoc(
        run.meta,
        &run.identity.citekey,
        run.identity.entity_id,
        pdf.pin,
    );
    let fields = DocumentFields {
        document_id: None,
        title: Some(run.meta.title.clone()),
        adoc_content: &adoc_content,
        idempotency_key: document_key(inputs, run, None),
    };
    let revision = write_and_import_paper_doc(document_write(workspace, inputs, run, fields))?;
    commit.record(revision.workspace_revision);
    Ok(revision.document_id)
}

fn import_updated_document(
    workspace: &mut mneme_store::Workspace,
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    existing: &ExistingPaperDocument,
    pin: PdfPin,
) -> Result<Option<mneme_doc::DocumentRevision>, crate::CliError> {
    let Some(adoc_content) = update_document_pdf_attribute(workspace, inputs, run, existing, pin)?
    else {
        return Ok(None);
    };
    let fields = DocumentFields {
        document_id: Some(existing.document_id),
        title: None,
        adoc_content: &adoc_content,
        idempotency_key: document_key(inputs, run, Some(pin)),
    };
    let revision = write_and_import_paper_doc(document_write(workspace, inputs, run, fields))?;
    Ok(Some(revision))
}

fn update_document_pdf_attribute(
    workspace: &mneme_store::Workspace,
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    existing: &ExistingPaperDocument,
    pin: PdfPin,
) -> Result<Option<String>, crate::CliError> {
    update_existing_doc_pdf_source(PdfAttributeUpdate {
        workspace,
        root: inputs.root,
        existing,
        doc_rel_path: &run.document_path,
        pin,
    })
}

fn document_key(inputs: &IngestInputs<'_>, run: &PaperRun<'_>, pin: Option<PdfPin>) -> String {
    match pin {
        Some(pin) => inputs.idempotency_key.map_or_else(
            || {
                format!(
                    "ingest-doc-pdf-{}-{}-{}",
                    inputs.scope,
                    run.meta.canonical_id,
                    pin.id.to_hex()
                )
            },
            |key| format!("{key}-doc-pdf"),
        ),
        None => inputs.idempotency_key.map_or_else(
            || format!("ingest-doc-{}-{}", inputs.scope, run.meta.canonical_id),
            |key| format!("{key}-doc"),
        ),
    }
}

struct DocumentFields<'a> {
    document_id: Option<mneme_core::RecordId>,
    title: Option<String>,
    adoc_content: &'a str,
    idempotency_key: String,
}

struct DocumentWrite<'a> {
    workspace: &'a mut mneme_store::Workspace,
    root: &'a std::path::Path,
    scope: &'a mneme_core::ScopeId,
    actor: &'a str,
    doc_rel_path: &'a str,
    document_id: Option<mneme_core::RecordId>,
    title: Option<String>,
    adoc_content: &'a str,
    idempotency_key: String,
}

fn document_write<'a>(
    workspace: &'a mut mneme_store::Workspace,
    inputs: &'a IngestInputs<'_>,
    run: &'a PaperRun<'_>,
    fields: DocumentFields<'a>,
) -> DocumentWrite<'a> {
    DocumentWrite {
        workspace,
        root: inputs.root,
        scope: inputs.scope,
        actor: inputs.actor,
        doc_rel_path: &run.document_path,
        document_id: fields.document_id,
        title: fields.title,
        adoc_content: fields.adoc_content,
        idempotency_key: fields.idempotency_key,
    }
}

fn write_and_import_paper_doc(
    request: DocumentWrite<'_>,
) -> Result<mneme_doc::DocumentRevision, crate::CliError> {
    request.write_working_file()?;
    let base_revision = current_workspace_revision(request.workspace)?;
    import_working_document(request, base_revision)
}

fn import_working_document(
    request: DocumentWrite<'_>,
    base_revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_doc::DocumentRevision, crate::CliError> {
    let import = mneme_doc::ImportRequest {
        actor: request.actor.to_owned(),
        scope: request.scope.clone(),
        base_revision,
        idempotency_key: request.idempotency_key,
        document_id: request.document_id,
        path: request.doc_rel_path.to_owned(),
        title: request.title,
        policy: crate::documentcmd::import_policy(),
        render_config: crate::documentcmd::render_config(),
    };
    mneme_doc::Documents::new(request.workspace)
        .import_working_file(import)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

impl<'a> DocumentWrite<'a> {
    fn write_working_file(&self) -> Result<(), crate::CliError> {
        let working_file = self.root.join("working").join(self.doc_rel_path);
        if let Some(parent) = working_file.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                crate::CliError::Message(format!("create working dir: {error}"))
            })?;
        }
        std::fs::write(&working_file, self.adoc_content.as_bytes()).map_err(|error| {
            crate::CliError::Message(format!("write {}: {error}", working_file.display()))
        })
    }
}

struct ExistingPaperDocument {
    document_id: mneme_core::RecordId,
    path: Option<String>,
    source_revision_id: Option<mneme_core::RecordId>,
}

struct PdfAttributeUpdate<'a> {
    workspace: &'a mneme_store::Workspace,
    root: &'a std::path::Path,
    existing: &'a ExistingPaperDocument,
    doc_rel_path: &'a str,
    pin: PdfPin,
}

fn update_existing_doc_pdf_source(
    update: PdfAttributeUpdate<'_>,
) -> Result<Option<String>, crate::CliError> {
    let current_text = read_existing_doc_text(&update)?;
    Ok(upsert_pdf_source_attribute(&current_text, update.pin))
}

fn read_existing_doc_text(update: &PdfAttributeUpdate<'_>) -> Result<String, crate::CliError> {
    if let Some(source_revision_id) = update.existing.source_revision_id
        && let Some(text) = retained_doc_text(update.workspace, source_revision_id)?
    {
        return Ok(text);
    }
    let working_file = update.root.join("working").join(update.doc_rel_path);
    std::fs::read_to_string(&working_file).map_err(|error| {
        crate::CliError::Message(format!("read {}: {error}", working_file.display()))
    })
}

fn retained_doc_text(
    workspace: &mneme_store::Workspace,
    source_revision_id: mneme_core::RecordId,
) -> Result<Option<String>, crate::CliError> {
    let Some(record) = lookup_record(workspace, source_revision_id)? else {
        return Ok(None);
    };
    let Some(retained) = retained_content(&record.payload) else {
        return Ok(None);
    };
    let bytes = mneme_store::payload::read(workspace.root(), retained.digest())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn retained_content(payload: &mneme_core::Payload) -> Option<mneme_core::RetainedSource> {
    let content = payload.get("content")?;
    let mneme_core::SourceContent::Retained(retained) =
        mneme_core::SourceContent::from_value(content, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    Some(retained)
}

fn upsert_pdf_source_attribute(adoc: &str, pin: PdfPin) -> Option<String> {
    let target_line = pdf_source_line(pin);
    let mut lines: Vec<String> = adoc.lines().map(str::to_owned).collect();
    if lines.iter().any(|line| line.trim() == target_line) {
        return None;
    }
    insert_pdf_source_line(&mut lines, target_line);
    Some(join_lines(lines))
}

fn pdf_source_line(pin: PdfPin) -> String {
    format!(
        ":pdf-source: mneme-pages:{}/{}",
        pin.id.to_hex(),
        pin.revision.to_hex()
    )
}

fn insert_pdf_source_line(lines: &mut Vec<String>, target_line: String) {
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
}

fn join_lines(lines: Vec<String>) -> String {
    let mut updated = lines.join("\n");
    updated.push('\n');
    updated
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
) -> Result<(Vec<ExistingPaperEntity>, std::collections::BTreeSet<String>), crate::CliError> {
    let mut papers = Vec::new();
    let mut citekeys = std::collections::BTreeSet::new();
    let mut query = paper_entity_query(scope);
    loop {
        let page = query_entity_page(workspace, &query)?;
        record_paper_entity_page(workspace, scope, &page, &mut papers, &mut citekeys)?;
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok((papers, citekeys))
}

fn paper_entity_query(scope: &mneme_core::ScopeId) -> mneme_store::EntityQuery {
    mneme_store::EntityQuery {
        scope: Some(scope.clone()),
        entity_type: Some("paper".to_owned()),
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    }
}

fn query_entity_page(
    workspace: &mneme_store::Workspace,
    query: &mneme_store::EntityQuery,
) -> Result<mneme_store::MetadataPage<mneme_store::EntityMetadata>, crate::CliError> {
    workspace
        .query_entities(query)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn record_paper_entity_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    page: &mneme_store::MetadataPage<mneme_store::EntityMetadata>,
    papers: &mut Vec<ExistingPaperEntity>,
    citekeys: &mut std::collections::BTreeSet<String>,
) -> Result<(), crate::CliError> {
    for row in &page.items {
        let Some(record) = lookup_record(workspace, row.record_id)? else {
            continue;
        };
        record_paper_entity(papers, citekeys, &record, scope);
    }
    Ok(())
}

fn find_document_for_entity_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    entity_id: mneme_core::RecordId,
) -> Result<Option<ExistingPaperDocument>, crate::CliError> {
    let mut after = None;
    loop {
        let page = query_document_page(workspace, scope, after)?;
        if let Some(document) = document_for_entity_in_page(workspace, entity_id, &page)? {
            return Ok(Some(document));
        }
        if !page.has_more {
            return Ok(None);
        }
        after = page.next_after;
    }
}

fn query_document_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    after: Option<mneme_core::RecordId>,
) -> Result<mneme_store::MetadataPage<mneme_store::DocumentMetadata>, crate::CliError> {
    workspace
        .query_documents(&mneme_store::DocumentQuery {
            scope: Some(scope.clone()),
            path: None,
            after,
            limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn document_for_entity_in_page(
    workspace: &mneme_store::Workspace,
    entity_id: mneme_core::RecordId,
    page: &mneme_store::MetadataPage<mneme_store::DocumentMetadata>,
) -> Result<Option<ExistingPaperDocument>, crate::CliError> {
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
    Ok(None)
}

fn property_string<'a>(
    props: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
) -> Option<&'a str> {
    let key = mneme_core::Value::symbol(name);
    props.get(&key).and_then(mneme_core::Value::as_string)
}

fn property_sequence<'a>(
    props: &'a std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    name: &str,
) -> Option<&'a [mneme_core::Value]> {
    let key = mneme_core::Value::symbol(name);
    props.get(&key).and_then(mneme_core::Value::as_sequence)
}

fn paper_entity_ids(
    props: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> Vec<String> {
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
    props: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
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
    citekeys: &mut std::collections::BTreeSet<String>,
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

fn disambiguate_citekey(base: &str, used: &std::collections::BTreeSet<String>) -> String {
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

struct EntityDraftInput<'a> {
    entity_id: mneme_core::RecordId,
    entity_rev: mneme_core::RevisionId,
    scope: &'a mneme_core::ScopeId,
    meta: &'a metadata::Paper,
    citekey: &'a str,
    paper_key: &'a str,
}

fn entity_draft_input<'a>(
    scope: &'a mneme_core::ScopeId,
    run: &'a PaperRun<'_>,
) -> EntityDraftInput<'a> {
    EntityDraftInput {
        entity_id: run.identity.entity_id,
        entity_rev: run.ids.entity_rev,
        scope,
        meta: run.meta,
        citekey: &run.identity.citekey,
        paper_key: &run.identity.paper_key,
    }
}

fn build_paper_entity_draft(input: EntityDraftInput<'_>) -> mneme_store::RecordDraft {
    let payload = paper_entity_payload(input.meta, entity_properties(&input));
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: input.entity_id,
        revision_id: input.entity_rev,
        predecessor: None,
        scope: input.scope.clone(),
        payload,
    }
}

fn entity_properties(
    input: &EntityDraftInput<'_>,
) -> std::collections::BTreeMap<mneme_core::Symbol, mneme_core::Value> {
    let mut properties = entity_id_properties(input);
    properties.extend(paper_label_properties(input));
    properties.extend(entity_bibliographic_properties(input.meta));
    properties
}

fn entity_id_properties(
    input: &EntityDraftInput<'_>,
) -> std::collections::BTreeMap<mneme_core::Symbol, mneme_core::Value> {
    let mut properties = std::collections::BTreeMap::new();
    properties.insert(
        mneme_core::Symbol::from("external-id"),
        mneme_core::Value::string(input.meta.canonical_id.clone()),
    );
    properties.insert(
        mneme_core::Symbol::from("external-ids"),
        mneme_core::Value::sequence(external_id_values(input)),
    );
    properties
}

fn external_id_values(input: &EntityDraftInput<'_>) -> Vec<mneme_core::Value> {
    let mut external_ids = collect_external_ids(input.meta);
    external_ids.push(format!("citekey:{}", input.citekey));
    external_ids
        .into_iter()
        .map(mneme_core::Value::string)
        .collect()
}

fn paper_label_properties(
    input: &EntityDraftInput<'_>,
) -> std::collections::BTreeMap<mneme_core::Symbol, mneme_core::Value> {
    let mut properties = std::collections::BTreeMap::new();
    properties.insert(
        mneme_core::Symbol::from("citekey"),
        mneme_core::Value::string(input.citekey.to_owned()),
    );
    properties.insert(
        mneme_core::Symbol::from("paper-key"),
        mneme_core::Value::string(input.paper_key.to_owned()),
    );
    properties
}

fn entity_bibliographic_properties(
    meta: &metadata::Paper,
) -> std::collections::BTreeMap<mneme_core::Symbol, mneme_core::Value> {
    let mut properties = entity_author_properties(meta);
    if let Some(published) = &meta.published_date {
        properties.insert(
            mneme_core::Symbol::from("published"),
            mneme_core::Value::string(published.clone()),
        );
    }
    properties.insert(
        mneme_core::Symbol::from("source-url"),
        mneme_core::Value::string(meta.source_url.clone()),
    );
    properties
}

fn entity_author_properties(
    meta: &metadata::Paper,
) -> std::collections::BTreeMap<mneme_core::Symbol, mneme_core::Value> {
    let mut properties = std::collections::BTreeMap::new();
    properties.insert(
        mneme_core::Symbol::from("authors"),
        mneme_core::Value::sequence(
            meta.authors
                .iter()
                .cloned()
                .map(mneme_core::Value::string)
                .collect(),
        ),
    );
    properties
}

fn paper_entity_payload(
    meta: &metadata::Paper,
    properties: std::collections::BTreeMap<mneme_core::Symbol, mneme_core::Value>,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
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
            mneme_core::Value::symbol_dictionary(properties),
        ),
    ])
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
    pdf_pin: Option<PdfPin>,
) -> String {
    let mut out = render_paper_header(meta, citekey, entity_id);
    render_pdf_attribute(&mut out, pdf_pin);
    out.push('\n');
    if let Some(abstract_text) = &meta.abstract_text {
        render_paper_abstract(&mut out, abstract_text);
    }
    out
}

fn render_paper_header(
    meta: &metadata::Paper,
    citekey: &str,
    entity_id: mneme_core::RecordId,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("= {}\n", meta.title));
    out.push_str(&format!(":entity-id: {}\n", entity_id.to_hex()));
    out.push_str(&format!(":citekey: {citekey}\n"));
    render_paper_ids(&mut out, meta);
    render_paper_byline(&mut out, meta);
    out.push_str(&format!(":source-url: {}\n", meta.source_url));
    out
}

fn render_paper_ids(out: &mut String, meta: &metadata::Paper) {
    if let Some(arxiv) = &meta.arxiv_id {
        out.push_str(&format!(":arxiv-id: {arxiv}\n"));
    }
    if let Some(doi) = &meta.doi {
        out.push_str(&format!(":doi: {doi}\n"));
    }
}

fn render_paper_byline(out: &mut String, meta: &metadata::Paper) {
    if !meta.authors.is_empty() {
        out.push_str(&format!(":author: {}\n", meta.authors.join(", ")));
    }
    if let Some(published) = &meta.published_date {
        out.push_str(&format!(":published: {published}\n"));
    }
}

fn render_pdf_attribute(out: &mut String, pdf_pin: Option<PdfPin>) {
    if let Some(pin) = pdf_pin {
        out.push_str(&format!(
            ":pdf-source: mneme-pages:{}/{}\n",
            pin.id.to_hex(),
            pin.revision.to_hex()
        ));
    }
}

fn render_paper_abstract(out: &mut String, abstract_text: &str) {
    out.push_str("== Abstract\n\n");
    out.push_str(abstract_text);
    out.push('\n');
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IngestDisposition {
    DryRun,
    Committed,
    Replayed,
}

struct ReceiptInput<'a> {
    meta: &'a metadata::Paper,
    citekey: &'a str,
    entity_id: mneme_core::RecordId,
    metadata_source_id: mneme_core::RecordId,
    pdf_pin: Option<PdfPin>,
    document_id: mneme_core::RecordId,
    document_path: &'a str,
    workspace_revision: mneme_core::WorkspaceRevisionId,
    disposition: IngestDisposition,
}

struct DispositionFlags {
    committed: bool,
    dry_run: bool,
    replayed: bool,
}

fn disposition_flags(disposition: IngestDisposition) -> DispositionFlags {
    DispositionFlags {
        committed: disposition == IngestDisposition::Committed,
        dry_run: disposition == IngestDisposition::DryRun,
        replayed: disposition == IngestDisposition::Replayed,
    }
}

fn dry_run_receipt(
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    pdf: &PdfDownload,
) -> serde_json::Value {
    build_receipt(ReceiptInput {
        meta: inputs.meta,
        citekey: &run.identity.citekey,
        entity_id: run.identity.entity_id,
        metadata_source_id: run.ids.metadata_source_id,
        pdf_pin: pdf.pin,
        document_id: run.existing.document_id(run.ids.predicted_document_id),
        document_path: &run.document_path,
        workspace_revision: run.base_revision,
        disposition: IngestDisposition::DryRun,
    })
}

fn final_receipt(
    inputs: &IngestInputs<'_>,
    run: &PaperRun<'_>,
    pdf: &PdfDownload,
    document_id: mneme_core::RecordId,
    commit: &CommitState,
) -> serde_json::Value {
    build_receipt(ReceiptInput {
        meta: inputs.meta,
        citekey: &run.identity.citekey,
        entity_id: run.identity.entity_id,
        metadata_source_id: run.ids.metadata_source_id,
        pdf_pin: pdf.pin,
        document_id,
        document_path: &run.document_path,
        workspace_revision: commit.revision,
        disposition: commit.disposition(),
    })
}

fn build_receipt(input: ReceiptInput<'_>) -> serde_json::Value {
    let flags = disposition_flags(input.disposition);
    receipt_json(input, flags)
}

fn receipt_json(input: ReceiptInput<'_>, flags: DispositionFlags) -> serde_json::Value {
    serde_json::json!({
        "schema": "mneme.ingest.receipt.v1",
        "committed": flags.committed,
        "dry_run": flags.dry_run,
        "replayed": flags.replayed,
        "workspace_revision": input.workspace_revision.to_hex(),
        "canonical_id": input.meta.canonical_id,
        "citekey": input.citekey,
        "entity_id": input.entity_id.to_hex(),
        "metadata_source_id": input.metadata_source_id.to_hex(),
        "pdf_source_id": input.pdf_pin.map(|pin| pin.id.to_hex()),
        "pdf_source_revision": input.pdf_pin.map(|pin| pin.revision.to_hex()),
        "document_id": input.document_id.to_hex(),
        "document_path": input.document_path,
        "metadata": receipt_metadata(input.meta),
    })
}

fn receipt_metadata(meta: &metadata::Paper) -> serde_json::Value {
    serde_json::json!({
        "title": meta.title,
        "authors": meta.authors,
        "published_date": meta.published_date,
        "published_year": meta.published_year,
        "arxiv_id": meta.arxiv_id,
        "doi": meta.doi,
        "source_url": meta.source_url,
        "pdf_url": meta.pdf_url,
    })
}

struct RetainedPdfHex<'a> {
    id: &'a str,
    revision: &'a str,
}

struct Conversion<'a> {
    invocation: &'a IngestInvocation,
    target: ConvertTarget,
    receipt: &'a mut serde_json::Value,
}

fn apply_conversion(
    invocation: &IngestInvocation,
    target: ConvertTarget,
    receipt: &mut serde_json::Value,
) -> Result<(), crate::CliError> {
    let hex = conversion_targets(receipt)?;
    if invocation.dry_run {
        return Ok(());
    }
    let pin = pinned_source(hex)?;
    let mut conversion = Conversion {
        invocation,
        target,
        receipt,
    };
    convert_retained_pdf(&mut conversion, pin)
}

fn conversion_targets(receipt: &serde_json::Value) -> Result<RetainedPdfHex<'_>, crate::CliError> {
    let Some(id) = receipt["pdf_source_id"].as_str() else {
        return Err(crate::CliError::Message(
            "--convert requires a retained PDF (pass --retain-pdf)".to_owned(),
        ));
    };
    let Some(revision) = receipt["pdf_source_revision"].as_str() else {
        return Err(crate::CliError::Message(
            "--convert requires a retained PDF revision (pass --retain-pdf)".to_owned(),
        ));
    };
    Ok(RetainedPdfHex { id, revision })
}

fn pinned_source(hex: RetainedPdfHex<'_>) -> Result<mneme_core::SourcePin, crate::CliError> {
    let pdf_id = mneme_core::RecordId::from_hex(hex.id)
        .map_err(|msg| crate::CliError::Message(msg.to_owned()))?;
    let pdf_rev = mneme_core::RevisionId::from_hex(hex.revision)
        .map_err(|msg| crate::CliError::Message(msg.to_owned()))?;
    Ok(mneme_core::SourcePin::new(pdf_id, pdf_rev))
}

fn convert_retained_pdf(
    conversion: &mut Conversion<'_>,
    pin: mneme_core::SourcePin,
) -> Result<(), crate::CliError> {
    let converted = export_derived_document(conversion, pin)?;
    store_conversion_result(conversion, converted)
}

fn export_derived_document(
    conversion: &Conversion<'_>,
    pin: mneme_core::SourcePin,
) -> Result<serde_json::Value, crate::CliError> {
    let citekey = conversion.receipt["citekey"]
        .as_str()
        .unwrap_or(&conversion.invocation.meta.citekey);
    let derived_path = format!("derived/{citekey}.adoc");
    crate::pagescmd::convert::export_source(
        &conversion.invocation.root,
        conversion.invocation.actor.trim(),
        &conversion.invocation.scope,
        pin,
        conversion_options(conversion, &derived_path),
    )
}

fn conversion_options<'a>(
    conversion: &'a Conversion<'_>,
    derived_path: &'a str,
) -> crate::pagescmd::convert::Options<'a> {
    crate::pagescmd::convert::Options {
        format: conversion.target.into_convert_format(),
        backend: crate::pagescmd::convert::Backend::Auto,
        out: None,
        allow_network: false,
        source_url: Some(conversion.invocation.meta.source_url.as_str()),
        title: Some(conversion.invocation.meta.title.as_str()),
        path: Some(derived_path),
        retain_epub: matches!(conversion.target, ConvertTarget::Epub | ConvertTarget::Both),
    }
}

fn store_conversion_result(
    conversion: &mut Conversion<'_>,
    converted: serde_json::Value,
) -> Result<(), crate::CliError> {
    let updated_revision = mneme_store::Workspace::open_read_only(
        &conversion.invocation.root,
        crate::workspace_config(),
    )
    .and_then(|workspace| workspace.current_revision())
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if let Some(object) = conversion.receipt.as_object_mut() {
        object.insert(
            "workspace_revision".to_owned(),
            serde_json::Value::String(updated_revision.to_hex()),
        );
        object.insert("converted".to_owned(), converted);
    }
    Ok(())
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
            IngestInputs {
                root: dir.path(),
                scope: &scope,
                actor: "local-operator",
                idempotency_key: None,
                meta: &meta,
                pdf_mode: PdfMode::Retain(&transport),
                execution_mode: ExecutionMode::Commit,
            },
        )
        .map_err(|e| e.to_string())?;

        assert_eq!(first["committed"], true);
        assert_eq!(first["replayed"], false);
        assert_eq!(first["citekey"], "quek2026memo");
        assert!(first["pdf_source_id"].as_str().is_some());

        let second = ingest_with_transport(
            &mut workspace,
            IngestInputs {
                root: dir.path(),
                scope: &scope,
                actor: "local-operator",
                idempotency_key: None,
                meta: &meta,
                pdf_mode: PdfMode::Retain(&transport),
                execution_mode: ExecutionMode::Commit,
            },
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
            IngestInputs {
                root: dir.path(),
                scope: &scope,
                actor: "local-operator",
                idempotency_key: None,
                meta: &meta,
                pdf_mode: PdfMode::Retain(&transport),
                execution_mode: ExecutionMode::Commit,
            },
        );
        assert!(err.is_err());
        Ok(())
    }
}
