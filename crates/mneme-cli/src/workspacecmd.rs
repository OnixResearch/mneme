//! Workspace commands for the `mneme` CLI.
//!
//! The CLI is an imperative adapter: it parses a versioned command document,
//! converts typed values into store drafts, and prints outcomes. All validation,
//! credential/scope checks, transactions, and recovery remain in `mneme-store`.

use serde::Deserialize;

const COMMAND_FORMAT: &str = "mneme.workspace-command";
const COMMAND_VERSION: u32 = 1;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommandDocument {
    format: String,
    version: u32,
    base_revision: String,
    actor: String,
    scope: ScopeDocument,
    idempotency_key: String,
    #[serde(default = "Vec::new")]
    records: Vec<serde_json::Value>,
    #[serde(default = "Vec::new")]
    source_blobs: Vec<BlobDocument>,
    #[serde(default = "Vec::new")]
    publications: Vec<PublicationDocument>,
    #[serde(default = "Vec::new")]
    import_candidates: Vec<CandidateDocument>,
}
#[derive(Deserialize)]
struct ScopeDocument {
    class: String,
    local: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BlobDocument {
    /// Inline base64 bytes; mutually exclusive with `file_path`.
    bytes: Option<String>,
    /// Local file streamed into the blob store; mutually exclusive with `bytes`.
    file_path: Option<String>,
    media_type: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PublicationDocument {
    path: String,
    expected_previous: Option<String>,
    bytes: String,
}
#[derive(Deserialize)]
struct CandidateDocument {
    path: String,
    bytes: String,
}
/// Execute one workspace command.
pub(crate) fn run(command: crate::WorkspaceCmd) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        crate::WorkspaceCmd::Init { root } => run_init(root),
        crate::WorkspaceCmd::Status { root } => run_status(root),
        crate::WorkspaceCmd::Snapshot { root } => run_snapshot(root),
        crate::WorkspaceCmd::Commit {
            root,
            command,
            allow_mixed_scope_class,
        } => run_commit(root, command, allow_mixed_scope_class),
        crate::WorkspaceCmd::Recover { root } => run_recover(root),
        crate::WorkspaceCmd::Publish { root } => run_publish(root),
        crate::WorkspaceCmd::Barrier { root } => run_barrier(root),
        crate::WorkspaceCmd::ExportLedger { root, out } => {
            run_export_ledger(ExportLedgerRequest { root, out })
        }
        crate::WorkspaceCmd::Restore { root, ledger } => run_restore(root, ledger),
        crate::WorkspaceCmd::Backup { root, out, scope } => {
            run_backup(BackupRequest { root, out, scope })
        }
        crate::WorkspaceCmd::RestoreBackup { root, archive } => run_restore_backup(root, archive),
        crate::WorkspaceCmd::Verify { root, quick } => run_verify(root, quick),
        crate::WorkspaceCmd::Scrub { root } => run_scrub(root),
        crate::WorkspaceCmd::Record { root, record_id } => {
            let record_id = crate::parse_record_id(&record_id)?;
            let workspace = open_read_only(&root)?;
            let envelope = workspace
                .current_record(record_id)
                .map_err(store_error)?
                .ok_or_else(|| {
                    crate::CliError::Message(format!("record {} was not found", record_id.to_hex()))
                })?;
            let document = mneme_core::encode_document(&envelope.to_value());
            print_json(&document)
        }
    }
}

fn open_read_only(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, workspace_config()).map_err(store_error)
}

fn run_init(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let workspace =
        mneme_store::Workspace::create(&root, workspace_config()).map_err(store_error)?;
    print_json(&status_json(&workspace)?)
}

fn run_status(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    // `Workspace::status` reads the revision, sequence, counts and generation
    // in one transaction, so the reported fields always describe one commit.
    let workspace = open_read_only(&root)?;
    print_json(&status_json(&workspace)?)
}

fn run_snapshot(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let workspace = open_read_only(&root)?;
    print_json(&snapshot_json(&workspace)?)
}

/// The mixed-scope-class policy a `--allow-mixed-scope-class` flag selects.
pub(crate) fn mixed_scope_class_policy(
    allow_mixed_scope_class: bool,
) -> mneme_store::MixedScopeClassPolicy {
    if allow_mixed_scope_class {
        mneme_store::MixedScopeClassPolicy::Allow
    } else {
        mneme_store::MixedScopeClassPolicy::Reject
    }
}

fn run_commit(
    root: std::path::PathBuf,
    command: String,
    allow_mixed_scope_class: bool,
) -> Result<std::process::ExitCode, crate::CliError> {
    let text = crate::read_input(Some(&command))?;
    let command = parse_command(&text)?;
    let mut workspace =
        mneme_store::Workspace::open(&root, workspace_config()).map_err(store_error)?;
    workspace.set_mixed_scope_class_policy(mixed_scope_class_policy(allow_mixed_scope_class));
    let outcome = workspace.commit(command).map_err(store_error)?;
    print_json(&serde_json::json!({
        "revision": outcome.revision.to_hex(),
        "sequence": outcome.sequence,
        "manifestDigest": outcome.manifest_digest.to_hex(),
        "eligibilityGeneration": outcome.eligibility_generation,
        "publications": outcome.publications.iter().map(publication_json).collect::<Vec<_>>(),
    }))
}

fn run_recover(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace =
        mneme_store::Workspace::open(&root, workspace_config()).map_err(store_error)?;
    let report = workspace.recover().map_err(store_error)?;
    print_json(&serde_json::json!({
        "revision": report.revision.to_hex(),
        "stagedFilesRemoved": report.staged_files_removed,
        "orphanBlobsRemoved": report.orphan_blobs_removed,
        "workingTemporariesRemoved": report.working_temporaries_removed,
        "publications": report.publications.iter().map(publication_json).collect::<Vec<_>>(),
    }))
}

fn run_publish(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace =
        mneme_store::Workspace::open(&root, workspace_config()).map_err(store_error)?;
    let outcomes = workspace.publish_pending().map_err(store_error)?;
    print_json(&serde_json::json!(
        outcomes.iter().map(publication_json).collect::<Vec<_>>()
    ))
}

fn run_barrier(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace =
        mneme_store::Workspace::open(&root, workspace_config()).map_err(store_error)?;
    let generation = workspace
        .advance_eligibility_barrier()
        .map_err(store_error)?;
    print_json(&serde_json::json!({ "eligibilityGeneration": generation }))
}

struct BackupRequest {
    root: std::path::PathBuf,
    out: std::path::PathBuf,
    scope: String,
}

/// Export one complete portable backup for a scope.
fn run_backup(request: BackupRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&request.scope)?;
    // `export_portable` pins the export with a shared commit lock against concurrent sweeps.
    let workspace = crate::open_workspace(&request.root)?;
    let report = workspace
        .export_portable(&request.out, &scope)
        .map_err(store_error)?;
    print_json(&backup_json(&report))
}

fn backup_json(report: &mneme_store::portability::PortableExportReport) -> serde_json::Value {
    serde_json::json!({
        "archive": report.path.display().to_string(),
        "checksum": report.checksum,
        "bytes": report.bytes,
        "scope": report.scope.to_string(),
        "revision": report.revision.to_hex(),
        "sequence": report.sequence,
        "generation": report.generation,
        "records": report.record_count,
        "revisions": report.revision_count,
        "blobs": report.blob_count,
        "omissions": omissions_json(&report.omissions),
    })
}

/// Restore a portable backup into a new workspace directory.
fn run_restore_backup(
    root: std::path::PathBuf,
    archive: std::path::PathBuf,
) -> Result<std::process::ExitCode, crate::CliError> {
    let report = mneme_store::portability::restore(&archive, &root, workspace_config())
        .map_err(store_error)?;
    print_json(&serde_json::json!({
        "destination": report.destination.display().to_string(),
        "scope": report.scope.to_string(),
        "revision": report.revision.to_hex(),
        "sequence": report.sequence,
        "records": report.record_count,
        "revisions": report.revision_count,
        "blobs": report.blob_count,
        "rewrittenPredecessors": report.rewritten_predecessors,
        "ambiguousPublicationPaths": report.ambiguous_publication_paths,
        "publications": report.publications.iter().map(publication_json).collect::<Vec<_>>(),
        "omissions": omissions_json(&report.omissions),
    }))
}

fn run_verify(
    root: std::path::PathBuf,
    is_quick: bool,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mode = if is_quick {
        mneme_store::VerifyMode::Quick
    } else {
        mneme_store::VerifyMode::Full
    };
    let report = mneme_store::verify_workspace(&root, mode).map_err(store_error)?;
    let is_healthy = report.is_healthy();
    crate::print_json(&verify_json(&report))?;
    if is_healthy {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::FAILURE)
    }
}

fn run_scrub(root: std::path::PathBuf) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace =
        mneme_store::Workspace::open(&root, workspace_config()).map_err(store_error)?;
    let outcome = workspace
        .scrub_workspace(&mneme_store::ScrubControl::new(), &mut |_| {})
        .map_err(store_error)?;
    let Some(report) = outcome.into_report() else {
        return Err(crate::CliError::Message("scrub was cancelled".to_owned()));
    };
    let is_payload_healthy =
        report.affected_digests.is_empty() && report.affected_records.is_empty();
    let is_healthy = is_payload_healthy
        && (report.verify.is_healthy()
            || report.is_projection_repaired
            || report.is_source_index_repaired);
    crate::print_json(&serde_json::json!({
        "healthy": is_healthy,
        "projectionRepaired": report.is_projection_repaired,
        "sourceIndexRepaired": report.is_source_index_repaired,
        "affectedDigests": report.affected_digests,
        "affectedRecords": report.affected_records,
        "verify": verify_json(&report.verify),
    }))?;
    if is_healthy {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::FAILURE)
    }
}

fn verify_json(report: &mneme_store::VerifyReport) -> serde_json::Value {
    serde_json::json!({
        "healthy": report.is_healthy(),
        "mode": report.mode.symbol(),
        "headRevision": report.head_revision,
        "blobsChecked": report.blobs_checked,
        "outboardsChecked": report.outboards_checked,
        "bytesVerified": report.bytes_verified,
        "bytesSized": report.bytes_sized,
        "recordsChecked": report.records_checked,
        "revisionsVerified": report.revisions_verified,
        "issues": report.issues.iter().map(verify_issue_json).collect::<Vec<_>>(),
        "orphans": report.orphans.iter().map(verify_orphan_json).collect::<Vec<_>>(),
    })
}

fn verify_issue_json(issue: &mneme_store::VerifyIssue) -> serde_json::Value {
    serde_json::json!({
        "kind": issue.kind.symbol(),
        "digest": issue.digest,
        "path": issue.path,
        "records": issue.records,
        "revision": issue.revision,
        "sequence": issue.sequence,
        "detail": issue.detail,
    })
}

fn verify_orphan_json(orphan: &mneme_store::OrphanBlob) -> serde_json::Value {
    serde_json::json!({
        "reason": orphan.reason.symbol(),
        "digest": orphan.digest,
        "path": orphan.path,
    })
}

/// Counted omissions as stable JSON objects.
fn omissions_json(
    omissions: &[mneme_store::portability::PortableOmission],
) -> Vec<serde_json::Value> {
    omissions
        .iter()
        .map(|omission| {
            serde_json::json!({
                "reason": omission.reason.clone(),
                "count": omission.count,
            })
        })
        .collect()
}

struct ExportLedgerRequest {
    root: std::path::PathBuf,
    out: std::path::PathBuf,
}

/// Export the current suppression ledger so a restored copy can be completed.
fn run_export_ledger(
    request: ExportLedgerRequest,
) -> Result<std::process::ExitCode, crate::CliError> {
    let workspace = open_read_only(&request.root)?;
    let ledger = workspace.export_suppression_ledger().map_err(store_error)?;
    std::fs::write(&request.out, &ledger).map_err(|error| {
        crate::CliError::Message(format!("cannot write {}: {error}", request.out.display()))
    })?;
    print_json(&serde_json::json!({
        "ledger": request.out.display().to_string(),
        "bytes": ledger.len(),
        "generation": workspace.eligibility_generation().map_err(store_error)?,
    }))
}

/// Apply one suppression ledger to a restored copy and report its cleanup.
///
/// The copy is opened through the restore entry point, which persists the
/// pending marker before anything is read, so an interruption cannot leave a
/// copy that silently serves pre-restore content.
fn run_restore(
    root: std::path::PathBuf,
    ledger: std::path::PathBuf,
) -> Result<std::process::ExitCode, crate::CliError> {
    // The marker is persisted before the ledger is even read: a missing,
    // malformed or foreign ledger must leave the copy refusing reads, not
    // serving the pre-restore content it was copied with.
    let mut workspace =
        mneme_store::Workspace::open_restored(&root, workspace_config()).map_err(store_error)?;
    let bytes = std::fs::read(&ledger).map_err(|error| {
        crate::CliError::Message(format!("cannot read {}: {error}", ledger.display()))
    })?;
    let described = describe_ledger(&bytes)?;
    workspace
        .apply_restore_suppression_ledger(&bytes)
        .map_err(store_error)?;
    let operation_id = format!(
        "restore-{}-{}",
        described.genesis.to_hex(),
        described.generation
    );
    let locations = workspace
        .retention_locations(&operation_id)
        .map_err(store_error)?;
    print_json(&serde_json::json!({
        "operationId": operation_id,
        "ledgerGeneration": described.generation,
        "generation": workspace.eligibility_generation().map_err(store_error)?,
        "tracked": locations.len(),
        "purged": locations.iter().filter(|location| {
            location.state == mneme_store::RetentionLocationState::Purged
        }).count(),
        "locations": locations.iter().map(restore_location_json).collect::<Vec<_>>(),
    }))
}

/// The identity a ledger names, read before the store validates it.
struct LedgerIdentity {
    generation: u64,
    genesis: mneme_core::WorkspaceRevisionId,
}

/// Read the generation and genesis revision a ledger names.
fn describe_ledger(bytes: &[u8]) -> Result<LedgerIdentity, crate::CliError> {
    let value = mneme_core::binary::decode(bytes).map_err(|diagnostic| {
        crate::CliError::Message(format!(
            "retention ledger is not canonical Preserves: {diagnostic}"
        ))
    })?;
    let record = value
        .as_record()
        .ok_or_else(|| crate::CliError::Message("retention ledger is not a record".to_owned()))?;
    let fields = record.fields();
    if record.label() != &mneme_core::Value::symbol("retention-state") || fields.len() < 3 {
        return Err(crate::CliError::Message(
            "retention ledger has an unsupported envelope".to_owned(),
        ));
    }
    let generation = fields[1]
        .as_integer()
        .and_then(mneme_core::SignedInteger::to_i64)
        .and_then(|generation| u64::try_from(generation).ok())
        .ok_or_else(|| {
            crate::CliError::Message("retention ledger generation is not a u64".to_owned())
        })?;
    let genesis =
        mneme_core::WorkspaceRevisionId::from_value(&fields[2], &mneme_core::Path::root().index(2))
            .map_err(crate::diagnostic_error)?;
    Ok(LedgerIdentity {
        generation,
        genesis,
    })
}

fn restore_location_json(
    location: &mneme_store::RetentionLocationStateRecord,
) -> serde_json::Value {
    serde_json::json!({
        "id": location.location_id,
        "kind": location.location_kind,
        "locator": location.locator,
        "state": location.state.as_str(),
        "attempts": location.attempts,
        "verified": location.verified,
        "detail": location.detail_code,
    })
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    crate::workspace_config()
}
fn parse_command(text: &str) -> Result<mneme_store::CommitCommand, crate::CliError> {
    let document: CommandDocument =
        serde_json::from_str(text).map_err(|error| crate::CliError::Message(error.to_string()))?;
    check_command_header(&document)?;
    commit_command(document)
}

fn commit_command(
    document: CommandDocument,
) -> Result<mneme_store::CommitCommand, crate::CliError> {
    let scope = parse_scope_document(document.scope)?;
    let base = mneme_core::WorkspaceRevisionId::from_hex(&document.base_revision)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    Ok(mneme_store::CommitCommand {
        base,
        actor: document.actor,
        scope,
        idempotency_key: document.idempotency_key,
        records: record_drafts(document.records)?,
        source_blobs: blob_drafts(document.source_blobs)?,
        publications: publication_drafts(document.publications)?,
        import_candidates: candidate_drafts(document.import_candidates)?,
        retention: None,
    })
}

fn check_command_header(document: &CommandDocument) -> Result<(), crate::CliError> {
    if document.format != COMMAND_FORMAT || document.version != COMMAND_VERSION {
        return Err(crate::CliError::Message(format!(
            "expected {COMMAND_FORMAT} version {COMMAND_VERSION}"
        )));
    }
    Ok(())
}

fn parse_scope_document(document: ScopeDocument) -> Result<mneme_core::ScopeId, crate::CliError> {
    let class = mneme_core::ScopeClass::parse(&document.class).ok_or_else(|| {
        crate::CliError::Message(format!("unknown scope class {:?}", document.class))
    })?;
    mneme_core::ScopeId::new(class, document.local)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn record_drafts(
    records: Vec<serde_json::Value>,
) -> Result<Vec<mneme_store::RecordDraft>, crate::CliError> {
    let mut drafts = Vec::with_capacity(records.len());
    for record in records {
        drafts.push(record_draft(&record)?);
    }
    Ok(drafts)
}

fn record_draft(record: &serde_json::Value) -> Result<mneme_store::RecordDraft, crate::CliError> {
    let value = mneme_core::decode_value(record, &mneme_core::Path::root())
        .map_err(crate::diagnostic_error)?;
    let envelope =
        mneme_core::RecordEnvelope::from_value(&value).map_err(crate::CliError::Diagnostics)?;
    Ok(mneme_store::RecordDraft {
        schema_version: envelope.schema_version,
        kind: envelope.kind,
        record_id: envelope.record_id,
        revision_id: envelope.revision_id,
        predecessor: envelope.predecessor,
        scope: envelope.scope,
        payload: envelope.payload,
    })
}

fn blob_drafts(
    blobs: Vec<BlobDocument>,
) -> Result<Vec<mneme_store::SourceBlobDraft>, crate::CliError> {
    let mut drafts = Vec::with_capacity(blobs.len());
    for blob in blobs {
        drafts.push(blob_draft(blob)?);
    }
    Ok(drafts)
}

fn publication_drafts(
    publications: Vec<PublicationDocument>,
) -> Result<Vec<mneme_store::PublicationDraft>, crate::CliError> {
    let mut drafts = Vec::with_capacity(publications.len());
    for publication in publications {
        drafts.push(mneme_store::PublicationDraft {
            path: publication.path,
            expected_previous: publication
                .expected_previous
                .map(|hex| parse_raw_digest(&hex))
                .transpose()?,
            bytes: decode_base64(&publication.bytes, "publication")?,
        });
    }
    Ok(drafts)
}

fn candidate_drafts(
    candidates: Vec<CandidateDocument>,
) -> Result<Vec<mneme_store::ImportCandidateDraft>, crate::CliError> {
    let mut drafts = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        drafts.push(mneme_store::ImportCandidateDraft {
            path: candidate.path,
            bytes: decode_base64(&candidate.bytes, "import candidate")?,
        });
    }
    Ok(drafts)
}
/// Build one source-blob draft from exactly one of inline bytes or a file path.
fn blob_draft(blob: BlobDocument) -> Result<mneme_store::SourceBlobDraft, crate::CliError> {
    let media_type = mneme_core::Symbol::from(blob.media_type);
    match (blob.bytes, blob.file_path) {
        (Some(bytes), None) => Ok(mneme_store::SourceBlobDraft::inline(
            decode_base64(&bytes, "source blob")?,
            media_type,
        )),
        (None, Some(path)) => {
            mneme_store::SourceBlobDraft::from_file(std::path::Path::new(&path), media_type)
                .map_err(store_error)
        }
        (Some(_), Some(_)) => Err(crate::CliError::Message(
            "source blob: `bytes` and `filePath` are mutually exclusive".to_owned(),
        )),
        (None, None) => Err(crate::CliError::Message(
            "source blob: exactly one of `bytes` or `filePath` is required".to_owned(),
        )),
    }
}
fn decode_base64(text: &str, label: &str) -> Result<Vec<u8>, crate::CliError> {
    mneme_core::base64::decode(text)
        .map_err(|message| crate::CliError::Message(format!("{label}: {message}")))
}
fn parse_raw_digest(text: &str) -> Result<mneme_core::ContentDigest, crate::CliError> {
    let (algorithm, hex) = match text.split_once(':') {
        Some((prefix, rest)) => (parse_hash_algorithm(prefix)?, rest),
        None => (mneme_core::HashAlgorithm::Blake3, text),
    };
    let bytes = decode_digest_hex(hex)?;
    mneme_core::ContentDigest::from_parts(
        algorithm,
        mneme_core::EncodingProfile::RawBytesV1,
        mneme_core::ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn parse_hash_algorithm(prefix: &str) -> Result<mneme_core::HashAlgorithm, crate::CliError> {
    mneme_core::HashAlgorithm::parse(prefix)
        .ok_or_else(|| crate::CliError::Message(format!("unsupported digest algorithm '{prefix}'")))
}

fn decode_digest_hex(hex: &str) -> Result<[u8; 32], crate::CliError> {
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(crate::CliError::Message(
            "expected-previous digest must be 64 hexadecimal digits (optionally prefixed with sha256: or blake3:)".to_owned(),
        ));
    }
    let mut bytes = [0_u8; 32];
    for (index, chunk) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        bytes[index] = (nibble(chunk[0])? << 4) | nibble(chunk[1])?;
    }
    Ok(bytes)
}
fn nibble(byte: u8) -> Result<u8, crate::CliError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(crate::CliError::Message(
            "digest contains a non-hexadecimal character".to_owned(),
        )),
    }
}
fn store_error(error: mneme_store::Failure) -> crate::CliError {
    match error {
        mneme_store::Failure::Validation(diagnostics) => crate::CliError::Diagnostics(diagnostics),
        other => crate::CliError::Message(other.to_string()),
    }
}
fn status_json(workspace: &mneme_store::Workspace) -> Result<serde_json::Value, crate::CliError> {
    let status = workspace.status().map_err(store_error)?;
    let mixed_scope_warnings = mixed_scope_warnings(workspace, status.record_count);
    Ok(serde_json::json!({
        "revision": status.revision.to_hex(),
        "sequence": status.sequence,
        "eligibilityGeneration": status.eligibility_generation,
        "recordCount": status.record_count,
        "blobCount": status.blob_count,
        "pendingPublications": status.pending_publications,
        "mixedScopeWarnings": mixed_scope_warnings,
    }))
}

/// Detect active local scope names that appear under more than one scope class
/// (for example `project:foo` and `workspace:foo`) without failing status.
fn mixed_scope_warnings(
    workspace: &mneme_store::Workspace,
    record_count: usize,
) -> Vec<serde_json::Value> {
    if record_count == 0 {
        return Vec::new();
    }
    let Ok(counts) = workspace.active_scope_counts() else {
        return Vec::new();
    };
    scopes_by_local(&counts)
        .into_iter()
        .filter(|(_, classes)| classes.len() > 1)
        .map(|(local, classes)| mixed_scope_warning(local, &classes))
        .collect()
}

type ScopeClassCounts<'a> = std::collections::BTreeMap<&'a str, usize>;

fn scopes_by_local(
    counts: &std::collections::BTreeMap<mneme_core::ScopeId, usize>,
) -> std::collections::BTreeMap<&str, ScopeClassCounts<'_>> {
    let mut by_local = std::collections::BTreeMap::<_, ScopeClassCounts<'_>>::new();
    for (scope, count) in counts {
        let entry = by_local
            .entry(scope.local())
            .or_default()
            .entry(scope.class().symbol())
            .or_insert(0);
        *entry = entry.saturating_add(*count);
    }
    by_local
}

fn mixed_scope_warning(local: &str, class_counts: &ScopeClassCounts<'_>) -> serde_json::Value {
    let classes: Vec<_> = class_counts.keys().copied().collect();
    let scopes: Vec<_> = classes
        .iter()
        .map(|class| format!("{class}:{local}"))
        .collect();
    let record_counts: std::collections::BTreeMap<_, _> = scopes
        .iter()
        .map(String::as_str)
        .zip(class_counts.values().copied())
        .collect();
    serde_json::json!({
        "local": local,
        "classes": classes,
        "scopes": scopes,
        "recordCounts": record_counts,
        "message": mixed_scope_message(local, &record_counts),
    })
}

fn mixed_scope_message(
    local: &str,
    record_counts: &std::collections::BTreeMap<&str, usize>,
) -> String {
    format!(
        "local scope '{local}' spans multiple scope classes: {}",
        mixed_scope_detail(record_counts)
    )
}

fn mixed_scope_detail(record_counts: &std::collections::BTreeMap<&str, usize>) -> String {
    record_counts
        .iter()
        .map(|(scope, count)| format!("{scope} ({count})"))
        .collect::<Vec<_>>()
        .join(", ")
}
fn snapshot_json(workspace: &mneme_store::Workspace) -> Result<serde_json::Value, crate::CliError> {
    let snapshot = workspace.snapshot().map_err(store_error)?;
    let records: Vec<serde_json::Value> = snapshot
        .records
        .iter()
        .map(|record| {
            serde_json::json!({
                "recordId": record.record_id.to_hex(),
                "revisionId": record.revision_id.to_hex(),
                "kind": record.kind.symbol(),
                "schemaVersion": record.schema_version,
                "scope": record.scope.to_string(),
                "lifecycle": record.assertion_lifecycle().map(|lifecycle| lifecycle.symbol()),
                "recordedAt": record.recorded.at().to_rfc3339(),
                "recordedOrder": record.recorded.revision_order(),
                "fullDigest": record.full_digest().to_hex(),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "revision": snapshot.revision.to_hex(),
        "sequence": snapshot.sequence,
        "parent": snapshot.parent.map(|revision| revision.to_hex()),
        "manifestDigest": snapshot.manifest_digest.to_hex(),
        "eligibilityGeneration": snapshot.eligibility_generation,
        "records": records,
    }))
}
fn publication_json(outcome: &mneme_store::PublicationOutcome) -> serde_json::Value {
    serde_json::json!({
        "intentId": outcome.intent_id,
        "path": outcome.path,
        "state": outcome.state.as_str(),
        "observed": outcome.observed.map(|digest| digest.to_hex()),
        "detail": outcome.detail,
    })
}
fn print_json(value: &serde_json::Value) -> Result<std::process::ExitCode, crate::CliError> {
    crate::print_json(value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_raw_digest_accepts_optional_algorithm_prefix() -> Result<(), crate::CliError> {
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

        let bare = super::parse_raw_digest(hex)?;
        assert_eq!(bare.algorithm(), mneme_core::HashAlgorithm::Blake3);
        assert_eq!(bare.to_hex(), hex);

        let blake3 = super::parse_raw_digest(&format!("blake3:{hex}"))?;
        assert_eq!(blake3.algorithm(), mneme_core::HashAlgorithm::Blake3);
        assert_eq!(blake3.to_hex(), hex);

        let sha256 = super::parse_raw_digest(&format!("sha256:{hex}"))?;
        assert_eq!(sha256.algorithm(), mneme_core::HashAlgorithm::Sha256);
        assert_eq!(sha256.to_hex(), hex);

        assert!(super::parse_raw_digest(&format!("md5:{hex}")).is_err());
        Ok(())
    }
}
