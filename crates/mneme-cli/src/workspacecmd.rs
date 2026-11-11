//! Workspace commands for the `mneme` CLI.
//!
//! The CLI is an imperative adapter: it parses a versioned command document,
//! converts typed values into store drafts, and prints outcomes. All validation,
//! credential/scope checks, transactions, and recovery remain in `mneme-store`.
#![allow(non_trait_imports)] // Octet structural exception: domain-qualified names and macro-only imports are intentional
use crate::{CliError, WorkspaceCmd, diagnostic_error, read_input};
use mneme_core::{
    ContentDigest, EncodingProfile, HashAlgorithm, RecordEnvelope, ScopeClass, ScopeId, Symbol,
    ValueBoundary, WorkspaceRevisionId, base64, decode_value,
};
use mneme_store::{
    CommitCommand, ImportCandidateDraft, PublicationDraft, PublicationOutcome, RecordDraft,
    SourceBlobDraft, StoreError, Workspace,
};
use serde::Deserialize;
use serde_json::json;
use std::process::ExitCode;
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
    bytes: String,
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
#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub(crate) fn run(command: WorkspaceCmd) -> Result<ExitCode, CliError> {
    match command {
        WorkspaceCmd::Init { root } => {
            let workspace = Workspace::create(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            print_json(&status_json(&workspace)?)
        }
        WorkspaceCmd::Status { root } => {
            let workspace = Workspace::open(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            print_json(&status_json(&workspace)?)
        }
        WorkspaceCmd::Snapshot { root } => {
            let workspace = Workspace::open(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            print_json(&snapshot_json(&workspace)?)
        }
        WorkspaceCmd::Commit { root, command } => {
            let text = read_input(Some(&command))?;
            let command = parse_command(&text)?;
            let mut workspace = Workspace::open(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            let outcome = workspace.commit(command).map_err(store_error)?;
            print_json(&json!({
                "revision": outcome.revision.to_hex(),
                "sequence": outcome.sequence,
                "manifestDigest": outcome.manifest_digest.to_hex(),
                "eligibilityGeneration": outcome.eligibility_generation,
                "publications": outcome.publications.iter().map(publication_json).collect::<Vec<_>>(),
            }))
        }
        WorkspaceCmd::Recover { root } => {
            let mut workspace = Workspace::open(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            let report = workspace.recover().map_err(store_error)?;
            print_json(&json!({
                "revision": report.revision.to_hex(),
                "stagedFilesRemoved": report.staged_files_removed,
                "orphanBlobsRemoved": report.orphan_blobs_removed,
                "workingTemporariesRemoved": report.working_temporaries_removed,
                "publications": report.publications.iter().map(publication_json).collect::<Vec<_>>(),
            }))
        }
        WorkspaceCmd::Publish { root } => {
            let mut workspace = Workspace::open(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            let outcomes = workspace.publish_pending().map_err(store_error)?;
            print_json(&json!(
                outcomes.iter().map(publication_json).collect::<Vec<_>>()
            ))
        }
        WorkspaceCmd::Barrier { root } => {
            let mut workspace = Workspace::open(
                &root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )
            .map_err(store_error)?;
            let generation = workspace
                .advance_eligibility_barrier()
                .map_err(store_error)?;
            print_json(&json!({ "eligibilityGeneration": generation }))
        }
    }
}
fn parse_command(text: &str) -> Result<CommitCommand, CliError> {
    let document: CommandDocument =
        serde_json::from_str(text).map_err(|error| CliError::Message(error.to_string()))?;
    if document.format != COMMAND_FORMAT || document.version != COMMAND_VERSION {
        return Err(CliError::Message(format!(
            "expected {COMMAND_FORMAT} version {COMMAND_VERSION}"
        )));
    }
    let class = ScopeClass::parse(&document.scope.class).ok_or_else(|| {
        CliError::Message(format!("unknown scope class {:?}", document.scope.class))
    })?;
    let scope = ScopeId::new(class, document.scope.local)
        .map_err(|message| CliError::Message(message.to_owned()))?;
    let base = WorkspaceRevisionId::from_hex(&document.base_revision)
        .map_err(|message| CliError::Message(message.to_owned()))?;
    let mut records = Vec::with_capacity(document.records.len());
    for record in document.records {
        let value = decode_value(&record, &mneme_core::Path::root()).map_err(diagnostic_error)?;
        let envelope = RecordEnvelope::from_value(&value).map_err(CliError::Diagnostics)?;
        records.push(RecordDraft {
            schema_version: envelope.schema_version,
            kind: envelope.kind,
            record_id: envelope.record_id,
            revision_id: envelope.revision_id,
            predecessor: envelope.predecessor,
            scope: envelope.scope,
            payload: envelope.payload,
        });
    }
    let mut source_blobs = Vec::with_capacity(document.source_blobs.len());
    for blob in document.source_blobs {
        source_blobs.push(SourceBlobDraft {
            bytes: decode_base64(&blob.bytes, "source blob")?,
            media_type: Symbol::from(blob.media_type),
        });
    }
    let mut publications = Vec::with_capacity(document.publications.len());
    for publication in document.publications {
        publications.push(PublicationDraft {
            path: publication.path,
            expected_previous: publication
                .expected_previous
                .map(|hex| parse_raw_digest(&hex))
                .transpose()?,
            bytes: decode_base64(&publication.bytes, "publication")?,
        });
    }
    let mut import_candidates = Vec::with_capacity(document.import_candidates.len());
    for candidate in document.import_candidates {
        import_candidates.push(ImportCandidateDraft {
            path: candidate.path,
            bytes: decode_base64(&candidate.bytes, "import candidate")?,
        });
    }
    Ok(CommitCommand {
        base,
        actor: document.actor,
        scope,
        idempotency_key: document.idempotency_key,
        records,
        source_blobs,
        publications,
        import_candidates,
        retention: None,
    })
}
fn decode_base64(text: &str, label: &str) -> Result<Vec<u8>, CliError> {
    base64::decode(text).map_err(|message| CliError::Message(format!("{label}: {message}")))
}
fn parse_raw_digest(text: &str) -> Result<ContentDigest, CliError> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CliError::Message(
            "expected-previous digest must be 64 hexadecimal digits".to_owned(),
        ));
    }
    let mut bytes = [0_u8; 32];
    for (index, chunk) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        bytes[index] = (nibble(chunk[0])? << 4) | nibble(chunk[1])?;
    }
    ContentDigest::from_parts(
        HashAlgorithm::Sha256,
        EncodingProfile::RawBytesV1,
        ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(|message| CliError::Message(message.to_owned()))
}
fn nibble(byte: u8) -> Result<u8, CliError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(CliError::Message(
            "digest contains a non-hexadecimal character".to_owned(),
        )),
    }
}
fn store_error(error: StoreError) -> CliError {
    match error {
        StoreError::Validation(diagnostics) => CliError::Diagnostics(diagnostics),
        other => CliError::Message(other.to_string()),
    }
}
fn status_json(workspace: &Workspace) -> Result<serde_json::Value, CliError> {
    let status = workspace.status().map_err(store_error)?;
    Ok(json!({
        "revision": status.revision.to_hex(),
        "sequence": status.sequence,
        "eligibilityGeneration": status.eligibility_generation,
        "recordCount": status.record_count,
        "blobCount": status.blob_count,
        "pendingPublications": status.pending_publications,
    }))
}
fn snapshot_json(workspace: &Workspace) -> Result<serde_json::Value, CliError> {
    let snapshot = workspace.snapshot().map_err(store_error)?;
    let records: Vec<serde_json::Value> = snapshot
        .records
        .iter()
        .map(|record| {
            json!({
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
    Ok(json!({
        "revision": snapshot.revision.to_hex(),
        "sequence": snapshot.sequence,
        "parent": snapshot.parent.map(|revision| revision.to_hex()),
        "manifestDigest": snapshot.manifest_digest.to_hex(),
        "eligibilityGeneration": snapshot.eligibility_generation,
        "records": records,
    }))
}
fn publication_json(outcome: &PublicationOutcome) -> serde_json::Value {
    json!({
        "intentId": outcome.intent_id,
        "path": outcome.path,
        "state": outcome.state.as_str(),
        "observed": outcome.observed.map(|digest| digest.to_hex()),
        "detail": outcome.detail,
    })
}
fn print_json(value: &serde_json::Value) -> Result<ExitCode, CliError> {
    let rendered = serde_json::to_string_pretty(value)
        .map_err(|error| CliError::Message(error.to_string()))?;
    println!("{rendered}");
    Ok(ExitCode::SUCCESS)
}
