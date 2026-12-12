//! Source-first document commands.

mod office;
mod pathpattern;
mod stage;

/// Execute one document command.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub(crate) fn run(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        crate::DocumentCmd::Import(args) => run_import(args),
        command @ crate::DocumentCmd::ImportBatch { .. } => run_import_batch(command),
        command @ crate::DocumentCmd::Move { .. } => run_move(command),
        command @ crate::DocumentCmd::Bind { .. } => run_bind(command),
        command @ crate::DocumentCmd::Property { .. } => run_property(command),
        command @ crate::DocumentCmd::Preview { .. } => run_preview(command),
        command @ crate::DocumentCmd::Anchors { .. } => run_anchors(command),
        command @ crate::DocumentCmd::Extract { .. } => run_extract(command),
        command @ crate::DocumentCmd::List { .. } => run_list(command),
    }
}

fn run_list(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::List {
        root,
        scope,
        after,
        limit,
    } = command
    else {
        return Err(invalid_document_command());
    };
    let workspace = open_read_only(&root)?;
    let query = document_query(scope, after, limit)?;
    let page = workspace.query_documents(&query).map_err(store_error)?;
    print(&documents_page_json(&page))
}

fn document_query(
    scope: Option<String>,
    after: Option<String>,
    limit: Option<u32>,
) -> Result<mneme_store::DocumentQuery, crate::CliError> {
    Ok(mneme_store::DocumentQuery {
        scope: scope.as_deref().map(parse_scope).transpose()?,
        path: None,
        after: after.as_deref().map(parse_record).transpose()?,
        limit,
    })
}

fn documents_page_json(
    page: &mneme_store::MetadataPage<mneme_store::DocumentMetadata>,
) -> serde_json::Value {
    let documents = page.items.iter().map(document_json).collect::<Vec<_>>();
    serde_json::json!({
        "documents": documents,
        "hasMore": page.has_more,
        "nextAfter": page.next_after.map(|id| id.to_hex()),
    })
}

pub(crate) fn document_json(doc: &mneme_store::DocumentMetadata) -> serde_json::Value {
    serde_json::json!({
        "recordId": doc.record_id.to_hex(),
        "revisionId": doc.revision_id.to_hex(),
        "scope": doc.scope.to_string(),
        "path": doc.path,
        "title": doc.title,
        "sourceRevisionId": doc.source_revision_id.map(|id| id.to_hex()),
    })
}

fn invalid_document_command() -> crate::CliError {
    crate::CliError::Message("invalid document command dispatch".to_owned())
}

#[derive(clap::Args)]
pub(crate) struct ImportArgs {
    root: std::path::PathBuf,
    path: String,
    /// Stage bytes from an external file into the workspace working tree before
    /// importing (or validate those bytes directly when `--dry-run` is set).
    #[arg(long)]
    from_file: Option<std::path::PathBuf>,
    #[arg(long)]
    scope: String,
    #[arg(long)]
    actor: String,
    #[arg(long)]
    idempotency_key: String,
    #[arg(long)]
    document: Option<String>,
    #[arg(long)]
    title: Option<String>,
    #[arg(long)]
    dry_run: bool,
    /// Permit importing under a second scope class for an existing local scope name.
    #[arg(long)]
    allow_mixed_scope_class: bool,
}

enum ImportMode {
    DryRun,
    Commit,
}

impl ImportArgs {
    fn mode(&self) -> ImportMode {
        if self.dry_run {
            ImportMode::DryRun
        } else {
            ImportMode::Commit
        }
    }

    fn open_workspace(&self) -> Result<mneme_store::Workspace, crate::CliError> {
        match self.mode() {
            ImportMode::DryRun => open_read_only(&self.root),
            ImportMode::Commit => {
                let mut workspace = open(&self.root)?;
                workspace.set_mixed_scope_class_policy(
                    crate::workspacecmd::mixed_scope_class_policy(self.allow_mixed_scope_class),
                );
                Ok(workspace)
            }
        }
    }

    fn into_request(
        self,
        workspace: &mneme_store::Workspace,
    ) -> Result<mneme_doc::ImportRequest, crate::CliError> {
        let scope = parse_scope(&self.scope)?;
        let base_revision = workspace.current_revision().map_err(store_error)?;
        let document_id = self.document.as_deref().map(parse_record).transpose()?;
        Ok(mneme_doc::ImportRequest {
            actor: self.actor,
            scope,
            base_revision,
            idempotency_key: self.idempotency_key,
            document_id,
            path: self.path,
            title: self.title,
            policy: import_policy(),
            render_config: render_config(),
        })
    }
}

fn run_import(args: ImportArgs) -> Result<std::process::ExitCode, crate::CliError> {
    if let Some(format) = office::detect_format(&args.path, args.from_file.as_deref()) {
        return office::run_import(args, format);
    }
    if args.from_file.is_some() {
        return run_import_from_file(args);
    }
    let mode = args.mode();
    let mut workspace = args.open_workspace()?;
    let request = args.into_request(&workspace)?;
    let mut documents = mneme_doc::Documents::new(&mut workspace);
    match mode {
        ImportMode::DryRun => {
            let validated = documents
                .validate_working_file(request)
                .map_err(document_error)?;
            // A dry run of a document the real import would reject must not exit
            // successfully, or an operator reads "validation succeeded".
            print_invalid(&validated)
        }
        ImportMode::Commit => {
            let revision = documents
                .import_working_file(request)
                .map_err(document_error)?;
            print(&revision_json(&revision))
        }
    }
}

fn run_import_from_file(mut args: ImportArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let Some(source) = args.from_file.take() else {
        return Err(invalid_document_command());
    };
    let relative = stage::validate_logical_path(&args.path)?;
    let bytes = stage::read_external_source(&source)?;
    let mode = args.mode();
    let mut workspace = args.open_workspace()?;
    let target = stage::resolve_working_target(workspace.root(), &relative, &args.path)?;
    let request = args.into_request(&workspace)?;
    if request.actor.trim().is_empty() || request.idempotency_key.trim().is_empty() {
        return Err(crate::CliError::Message(
            "actor and idempotency key are required".to_owned(),
        ));
    }
    match mode {
        ImportMode::DryRun => {
            let documents = mneme_doc::Documents::new(&mut workspace);
            let validated = documents
                .validate_source(request, &bytes)
                .map_err(document_error)?;
            print_invalid(&validated)
        }
        ImportMode::Commit => {
            stage::publish_if_distinct(workspace.root(), &request.path, &source, &target, &bytes)?;
            let mut documents = mneme_doc::Documents::new(&mut workspace);
            let revision = documents
                .import_working_file(request)
                .map_err(document_error)?;
            print(&revision_json(&revision))
        }
    }
}

fn run_import_batch(
    command: crate::DocumentCmd,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::ImportBatch {
        root,
        scope,
        actor,
        idempotency_key,
        allow_mixed_scope_class,
        paths,
    } = command
    else {
        return Err(invalid_document_command());
    };
    import_batch(BatchCommand {
        root,
        scope,
        actor,
        idempotency_key,
        allow_mixed_scope_class,
        paths,
    })
}

struct BatchCommand {
    root: std::path::PathBuf,
    scope: String,
    actor: String,
    idempotency_key: String,
    allow_mixed_scope_class: bool,
    paths: Vec<String>,
}

fn import_batch(input: BatchCommand) -> Result<std::process::ExitCode, crate::CliError> {
    let expanded = expand_batch_paths(&input.root, &input.paths)?;
    let mut workspace = open(&input.root)?;
    workspace.set_mixed_scope_class_policy(crate::workspacecmd::mixed_scope_class_policy(
        input.allow_mixed_scope_class,
    ));
    let scope = parse_scope(&input.scope)?;
    let base = workspace.current_revision().map_err(store_error)?;
    let request = batch_request(input, expanded, base, scope);
    let revisions = mneme_doc::Documents::new(&mut workspace)
        .import_working_files(request)
        .map_err(document_error)?;
    print(&batch_report(&revisions))
}

fn batch_request(
    input: BatchCommand,
    expanded: Vec<String>,
    base: mneme_core::WorkspaceRevisionId,
    scope: mneme_core::ScopeId,
) -> mneme_doc::BatchImportRequest {
    mneme_doc::BatchImportRequest {
        actor: input.actor,
        scope,
        base_revision: base,
        idempotency_key: input.idempotency_key,
        documents: expanded
            .into_iter()
            .map(|path| mneme_doc::BatchDocument {
                path,
                title: None,
                document_id: None,
            })
            .collect(),
        policy: import_policy(),
        render_config: render_config(),
    }
}

fn batch_report(revisions: &[mneme_doc::DocumentRevision]) -> serde_json::Value {
    let workspace_revision = revisions
        .first()
        .map(|revision| revision.workspace_revision.to_hex());
    serde_json::json!({
        "workspaceRevision": workspace_revision,
        "count": revisions.len(),
        "documents": revisions.iter().map(revision_json).collect::<Vec<_>>(),
    })
}

/// Upper bound on directory entries visited while expanding globs.
const MAX_GLOB_VISITS: usize = 1_000_000;

/// Expand literal paths and globs against `<root>/working`, sorted and unique.
fn expand_batch_paths(
    root: &std::path::Path,
    patterns: &[String],
) -> Result<Vec<String>, crate::CliError> {
    let working = root.join(mneme_store::payload::WORKING_DIRECTORY);
    let mut found = std::collections::BTreeSet::new();
    let mut listing: Option<Vec<String>> = None;
    for pattern in patterns {
        expand_pattern(pattern, &working, &mut listing, &mut found)?;
    }
    Ok(found.into_iter().collect())
}

fn expand_pattern(
    pattern: &str,
    working: &std::path::Path,
    listing: &mut Option<Vec<String>>,
    found: &mut std::collections::BTreeSet<String>,
) -> Result<(), crate::CliError> {
    if !pattern.contains(['*', '?']) {
        found.insert(pattern.to_owned());
        return Ok(());
    }
    ensure_listing(working, listing)?;
    let before = found.len();
    collect_matches(pattern, listing, found);
    if found.len() == before {
        return Err(crate::CliError::Message(format!(
            "glob {pattern:?} matched no working files"
        )));
    }
    Ok(())
}

fn ensure_listing(
    working: &std::path::Path,
    listing: &mut Option<Vec<String>>,
) -> Result<(), crate::CliError> {
    if listing.is_some() {
        return Ok(());
    }
    *listing = Some(list_working_files(working)?);
    Ok(())
}

fn collect_matches(
    pattern: &str,
    listing: &Option<Vec<String>>,
    found: &mut std::collections::BTreeSet<String>,
) {
    let pattern = pathpattern::Pattern::new(pattern);
    for file in listing.iter().flatten() {
        if pattern.matches(file) && !found.contains(file) {
            found.insert(file.clone());
        }
    }
}

struct Directory {
    entries: std::fs::ReadDir,
    prefix: String,
}

impl Directory {
    fn open(path: &std::path::Path, prefix: String) -> Result<Self, crate::CliError> {
        Ok(Self {
            entries: read_entries(path)?,
            prefix,
        })
    }
}

/// Collect regular files below `directory` as `/`-separated relative paths.
/// Symbolic links are never followed.
fn list_working_files(directory: &std::path::Path) -> Result<Vec<String>, crate::CliError> {
    let mut visits = 0;
    let mut files = Vec::new();
    let mut pending = vec![Directory::open(directory, String::new())?];
    while let Some(current) = pending.last_mut() {
        let Some(entry) = current.entries.next() else {
            drop(pending.pop());
            continue;
        };
        let entry = entry.map_err(io_error)?;
        record_visit(&mut visits)?;
        let Some(relative) = working_relative_path(&entry, &current.prefix) else {
            continue;
        };
        collect_entry(&entry, relative, &mut pending, &mut files)?;
    }
    Ok(files)
}

fn collect_entry(
    entry: &std::fs::DirEntry,
    relative: String,
    pending: &mut Vec<Directory>,
    files: &mut Vec<String>,
) -> Result<(), crate::CliError> {
    let kind = entry.file_type().map_err(io_error)?;
    if kind.is_dir() {
        pending.reserve(1);
        pending.push(Directory::open(&entry.path(), relative)?);
    } else if kind.is_file() {
        files.reserve(1);
        files.push(relative);
    }
    Ok(())
}

fn read_entries(directory: &std::path::Path) -> Result<std::fs::ReadDir, crate::CliError> {
    std::fs::read_dir(directory)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", directory.display())))
}

fn record_visit(visits: &mut usize) -> Result<(), crate::CliError> {
    *visits = visits.saturating_add(1);
    if *visits >= MAX_GLOB_VISITS.saturating_add(1) {
        return Err(crate::CliError::Message(
            "glob expansion visited too many entries".to_owned(),
        ));
    }
    Ok(())
}

fn working_relative_path(entry: &std::fs::DirEntry, prefix: &str) -> Option<String> {
    let leaf = entry.file_name();
    if prefix.is_empty() {
        return leaf.into_string().ok();
    }
    let name = leaf.to_str()?;
    Some(format!("{prefix}/{name}"))
}

fn run_move(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::Move {
        root,
        document,
        path,
        title,
        scope,
        actor,
        idempotency_key,
    } = command
    else {
        return Err(crate::CliError::Message(
            "invalid document command dispatch".to_owned(),
        ));
    };
    let mut workspace = open(&root)?;
    let request = mneme_doc::MoveRequest {
        actor,
        scope: parse_scope(&scope)?,
        base_revision: workspace.current_revision().map_err(store_error)?,
        idempotency_key,
        document_id: parse_record(&document)?,
        path,
        title,
    };
    let revision = mneme_doc::Documents::new(&mut workspace)
        .move_document(request)
        .map_err(document_error)?;
    print(&revision_json(&revision))
}

fn run_bind(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::Bind {
        root,
        document,
        entity,
        clear,
        scope,
        actor,
        idempotency_key,
        publish,
    } = command
    else {
        return Err(crate::CliError::Message(
            "invalid document command dispatch".to_owned(),
        ));
    };
    if clear && entity.is_some() {
        return Err(crate::CliError::Message(
            "--clear cannot be combined with --entity".to_owned(),
        ));
    }
    let mut workspace = open(&root)?;
    let document_id = parse_record(&document)?;
    let current = mneme_doc::Documents::new(&mut workspace)
        .document(document_id)
        .map_err(document_error)?;
    let path = current
        .path
        .ok_or_else(|| crate::CliError::Message("document has no logical path".to_owned()))?;
    let request = mneme_doc::BindingRequest {
        import: mneme_doc::ImportRequest {
            actor,
            scope: parse_scope(&scope)?,
            base_revision: workspace.current_revision().map_err(store_error)?,
            idempotency_key,
            document_id: Some(document_id),
            path,
            title: None,
            policy: import_policy(),
            render_config: render_config(),
        },
        entity: entity.as_deref().map(parse_record).transpose()?,
        publish,
    };
    let revision = mneme_doc::Documents::new(&mut workspace)
        .patch_binding(request)
        .map_err(document_error)?;
    print(&revision_json(&revision))
}

fn run_property(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::Property {
        root,
        entity,
        property,
        value,
        scope,
        actor,
        idempotency_key,
    } = command
    else {
        return Err(crate::CliError::Message(
            "invalid document command dispatch".to_owned(),
        ));
    };
    let mut workspace = open(&root)?;
    let base = workspace.current_revision().map_err(store_error)?;
    let revision = mneme_doc::Documents::new(&mut workspace)
        .edit_entity_property(mneme_doc::EntityPropertyEditRequest {
            actor: &actor,
            scope: &parse_scope(&scope)?,
            base_revision: base,
            idempotency_key: &idempotency_key,
            entity_id: parse_record(&entity)?,
            property: &property,
            value: Some(mneme_core::Value::string(value)),
        })
        .map_err(document_error)?;
    print(&serde_json::json!({"workspaceRevision": revision.to_hex()}))
}

fn run_preview(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::Preview {
        root,
        document,
        revision,
        config,
    } = command
    else {
        return Err(invalid_document_command());
    };
    let mut workspace = open_read_only(&root)?;
    let revision = preview_revision(revision)?;
    let config = preview_config(config);
    let preview = mneme_doc::Documents::new(&mut workspace)
        .preview(parse_record(&document)?, revision, config)
        .map_err(document_error)?;
    print(&preview_json(&preview))
}

fn preview_revision(
    revision: Option<String>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, crate::CliError> {
    revision
        .as_deref()
        .map(mneme_core::WorkspaceRevisionId::from_hex)
        .transpose()
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn preview_config(version: Option<String>) -> mneme_doc::RenderConfig {
    version.map_or_else(mneme_doc::RenderConfig::default, |version| {
        mneme_doc::RenderConfig {
            version,
            ..render_config()
        }
    })
}

fn run_anchors(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::Anchors { root, document } = command else {
        return Err(invalid_document_command());
    };
    let mut workspace = open_read_only(&root)?;
    let anchors = mneme_doc::Documents::new(&mut workspace)
        .anchors(parse_record(&document)?)
        .map_err(document_error)?;
    print(&anchors_json(&anchors))
}

fn anchors_json(anchors: &[mneme_doc::AnchorRecord]) -> serde_json::Value {
    serde_json::json!({
        "anchors": anchors.iter().map(|anchor| serde_json::json!({
            "recordId": anchor.record_id.to_hex(),
            "source": anchor.source.source.to_hex(),
            "revision": anchor.source.revision.to_hex(),
            "span": anchor.span.map(|span| serde_json::json!({"start": span.start(), "end": span.end()})),
            "anchor": anchor.anchor,
            "label": anchor.label,
        })).collect::<Vec<_>>(),
    })
}

fn run_extract(command: crate::DocumentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::DocumentCmd::Extract { root, document } = command else {
        return Err(invalid_document_command());
    };
    let mut workspace = open_read_only(&root)?;
    let candidates = mneme_doc::Documents::new(&mut workspace)
        .extract_proposals(parse_record(&document)?)
        .map_err(document_error)?;
    print(&extractions_json(&candidates))
}

fn extractions_json(candidates: &[mneme_doc::ExtractionCandidate]) -> serde_json::Value {
    serde_json::json!({
        "candidates": candidates.iter().map(|candidate| serde_json::json!({
            "document": candidate.document.to_hex(),
            "originPath": candidate.origin_path,
            "source": candidate.source.source.to_hex(),
            "revision": candidate.source.revision.to_hex(),
            "span": {"start": candidate.span.start(), "end": candidate.span.end()},
            "text": candidate.text,
            "occurrences": candidate.occurrences.iter().map(|occurrence| serde_json::json!({
                "includingPath": occurrence.including_path,
                "targetPath": occurrence.target_path,
                "start": occurrence.directive_span.start(),
                "end": occurrence.directive_span.end(),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn import_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

pub(crate) fn render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn open(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    crate::open_workspace(root)
}

fn open_read_only(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config()).map_err(store_error)
}

fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, crate::CliError> {
    crate::parse_scope_id(text)
}

fn parse_record(text: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    crate::parse_record_id(text)
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn io_error(error: std::io::Error) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn document_error(error: mneme_doc::DocumentError) -> crate::CliError {
    match error {
        mneme_doc::DocumentError::Diagnostics(diagnostics) => {
            crate::CliError::Message(render_diagnostics(&diagnostics))
        }
        other => crate::CliError::Message(other.to_string()),
    }
}

fn render_diagnostics(diagnostics: &[mneme_doc::Diagnostic]) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| {
            format!(
                "{}:{}:{}: {}: {}",
                diagnostic.code,
                diagnostic.line,
                diagnostic.column,
                if diagnostic.fatal { "error" } else { "warning" },
                diagnostic.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn validated_json(validated: &mneme_doc::ValidatedDocument) -> serde_json::Value {
    serde_json::json!({
        "candidateId": validated.candidate_id,
        "baseRevision": validated.base_revision.to_hex(),
        "documentId": validated.document_id.map(|id| id.to_hex()),
        "path": validated.path,
        "title": validated.title,
        "entity": validated.entity.map(|id| id.to_hex()),
        "sourceDigest": validated.source_digest.to_hex(),
        "valid": validated.valid,
        "anchors": validated.anchors.iter().map(|anchor| serde_json::json!({
            "anchor": anchor.anchor,
            "label": anchor.label,
            "start": anchor.span.start(),
            "end": anchor.span.end(),
        })).collect::<Vec<_>>(),
        "includes": validated.includes.iter().map(|included| serde_json::json!({
            "path": included.path,
            "source": included.pin.source.to_hex(),
            "revision": included.pin.revision.to_hex(),
        })).collect::<Vec<_>>(),
        "diagnostics": diagnostics_json(&validated.diagnostics),
        "previewDiagnostics": diagnostics_json(&validated.preview_diagnostics),
        "previewHtml": validated.preview_html,
    })
}

fn revision_json(revision: &mneme_doc::DocumentRevision) -> serde_json::Value {
    serde_json::json!({
        "documentId": revision.document_id.to_hex(),
        "documentRevision": revision.document_revision.to_hex(),
        "source": revision.source.source.to_hex(),
        "sourceRevision": revision.source.revision.to_hex(),
        "sourceDigest": revision.source_digest.to_hex(),
        "workspaceRevision": revision.workspace_revision.to_hex(),
        "sequence": revision.sequence,
        "path": revision.path,
        "entity": revision.entity.map(|id| id.to_hex()),
        "anchors": revision.anchors.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "includes": revision.includes.iter().map(|included| serde_json::json!({
            "path": included.path,
            "source": included.pin.source.to_hex(),
            "revision": included.pin.revision.to_hex(),
            "digest": included.digest.map(mneme_core::ContentDigest::to_hex),
        })).collect::<Vec<_>>(),
        "publications": revision.publications.iter().map(|publication| serde_json::json!({
            "intentId": publication.intent_id,
            "path": publication.path,
            "state": publication.state.as_str(),
            "observed": publication.observed.map(mneme_core::ContentDigest::to_hex),
            "detail": publication.detail,
        })).collect::<Vec<_>>(),
    })
}

fn preview_json(preview: &mneme_doc::PreviewArtifact) -> serde_json::Value {
    serde_json::json!({
        "document": preview.document.to_hex(),
        "documentRevision": preview.document_revision.to_hex(),
        "workspaceRevision": preview.workspace_revision.to_hex(),
        "generation": preview.generation,
        "path": preview.path,
        "title": preview.title,
        "entity": preview.entity.map(|id| id.to_hex()),
        "source": preview.source.source.to_hex(),
        "sourceRevision": preview.source.revision.to_hex(),
        "sourceDigest": preview.source_digest.map(mneme_core::ContentDigest::to_hex),
        "sourceAvailable": preview.source_available,
        "configVersion": preview.config_version,
        "configFingerprint": preview.config_fingerprint,
        "processorVersion": preview.processor_version,
        "truncated": preview.truncated,
        "html": preview.html,
        "included": preview.included.iter().map(|included| serde_json::json!({
            "path": included.path,
            "source": included.pin.source.to_hex(),
            "revision": included.pin.revision.to_hex(),
            "digest": included.digest.map(mneme_core::ContentDigest::to_hex),
        })).collect::<Vec<_>>(),
        "occurrences": preview.occurrences.iter().map(|occurrence| serde_json::json!({
            "includingPath": occurrence.including_path,
            "targetPath": occurrence.target_path,
            "start": occurrence.directive_span.start(),
            "end": occurrence.directive_span.end(),
            "source": occurrence.source.source.to_hex(),
            "revision": occurrence.source.revision.to_hex(),
        })).collect::<Vec<_>>(),
        "diagnostics": diagnostics_json(&preview.diagnostics),
    })
}

fn diagnostics_json(diagnostics: &[mneme_doc::Diagnostic]) -> Vec<serde_json::Value> {
    diagnostics
        .iter()
        .map(|diagnostic| serde_json::json!({
            "code": diagnostic.code,
            "message": diagnostic.message,
            "line": diagnostic.line,
            "column": diagnostic.column,
            "fatal": diagnostic.fatal,
            "span": diagnostic.span.map(|span| serde_json::json!({"start": span.start(), "end": span.end()})),
        }))
        .collect()
}

fn print(value: &serde_json::Value) -> Result<std::process::ExitCode, crate::CliError> {
    crate::print_json(value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Report a validation result, failing the command when the document is not
/// importable.
fn print_invalid(
    validated: &mneme_doc::ValidatedDocument,
) -> Result<std::process::ExitCode, crate::CliError> {
    crate::print_json(&validated_json(validated))?;
    if validated.valid {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::from(2))
    }
}
