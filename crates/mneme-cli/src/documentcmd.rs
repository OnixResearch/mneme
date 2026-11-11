//! Source-first document commands.
#![allow(non_trait_imports)] // Octet structural exception: domain-qualified names and macro-only imports are intentional

use std::process::ExitCode;

use mneme_core::{ContentDigest, RecordId, ScopeClass, ScopeId, Value, WorkspaceRevisionId};
use mneme_doc::{
    BindingRequest, Diagnostic, DocumentError, Documents, ImportRequest, MoveRequest,
    PreviewArtifact, RenderConfig, ValidatedDocument,
};
use mneme_store::{StoreError, Workspace};
use serde_json::json;

use crate::{CliError, DocumentCmd};

/// Execute one document command.
#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub(crate) fn run(command: DocumentCmd) -> Result<ExitCode, CliError> {
    match command {
        DocumentCmd::Import {
            root,
            path,
            scope,
            actor,
            idempotency_key,
            document,
            title,
            dry_run,
        } => {
            let mut workspace = open(&root)?;
            let request = ImportRequest {
                actor,
                scope: parse_scope(&scope)?,
                base_revision: workspace.current_revision().map_err(store_error)?,
                idempotency_key,
                document_id: document.as_deref().map(parse_record).transpose()?,
                path,
                title,
                policy: mneme_doc::DocumentPolicy {
                    allowed_roots: vec![String::new()],
                    max_depth: 8,
                    max_inputs: 64,
                    max_total_source_bytes: 4 * 1024 * 1024,
                    max_expanded_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
                render_config: mneme_doc::RenderConfig {
                    version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                    include_entity_metadata: true,
                    max_output_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
            };
            let mut documents = Documents::new(&mut workspace);
            if dry_run {
                let validated = documents
                    .validate_working_file(request)
                    .map_err(document_error)?;
                print(&validated_json(&validated))
            } else {
                let revision = documents
                    .import_working_file(request)
                    .map_err(document_error)?;
                print(&revision_json(&revision))
            }
        }
        DocumentCmd::Move {
            root,
            document,
            path,
            title,
            scope,
            actor,
            idempotency_key,
        } => {
            let mut workspace = open(&root)?;
            let request = MoveRequest {
                actor,
                scope: parse_scope(&scope)?,
                base_revision: workspace.current_revision().map_err(store_error)?,
                idempotency_key,
                document_id: parse_record(&document)?,
                path,
                title,
            };
            let revision = Documents::new(&mut workspace)
                .move_document(request)
                .map_err(document_error)?;
            print(&revision_json(&revision))
        }
        DocumentCmd::Bind {
            root,
            document,
            entity,
            clear,
            scope,
            actor,
            idempotency_key,
            publish,
        } => {
            if clear && entity.is_some() {
                return Err(CliError::Message(
                    "--clear cannot be combined with --entity".to_owned(),
                ));
            }
            let mut workspace = open(&root)?;
            let document_id = parse_record(&document)?;
            let current = Documents::new(&mut workspace)
                .document(document_id)
                .map_err(document_error)?;
            let path = current
                .path
                .ok_or_else(|| CliError::Message("document has no logical path".to_owned()))?;
            let request = BindingRequest {
                import: ImportRequest {
                    actor,
                    scope: parse_scope(&scope)?,
                    base_revision: workspace.current_revision().map_err(store_error)?,
                    idempotency_key,
                    document_id: Some(document_id),
                    path,
                    title: None,
                    policy: mneme_doc::DocumentPolicy {
                        allowed_roots: vec![String::new()],
                        max_depth: 8,
                        max_inputs: 64,
                        max_total_source_bytes: 4 * 1024 * 1024,
                        max_expanded_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    },
                    render_config: mneme_doc::RenderConfig {
                        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                        include_entity_metadata: true,
                        max_output_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    },
                },
                entity: entity.as_deref().map(parse_record).transpose()?,
                publish,
            };
            let revision = Documents::new(&mut workspace)
                .patch_binding(request)
                .map_err(document_error)?;
            print(&revision_json(&revision))
        }
        DocumentCmd::Property {
            root,
            entity,
            property,
            value,
            scope,
            actor,
            idempotency_key,
        } => {
            let mut workspace = open(&root)?;
            let base = workspace.current_revision().map_err(store_error)?;
            let revision = Documents::new(&mut workspace)
                .edit_entity_property(
                    &actor,
                    &parse_scope(&scope)?,
                    base,
                    &idempotency_key,
                    parse_record(&entity)?,
                    &property,
                    Some(Value::string(value)),
                )
                .map_err(document_error)?;
            print(&json!({"workspaceRevision": revision.to_hex()}))
        }
        DocumentCmd::Preview {
            root,
            document,
            revision,
            config,
        } => {
            let mut workspace = open(&root)?;
            let revision = revision
                .as_deref()
                .map(WorkspaceRevisionId::from_hex)
                .transpose()
                .map_err(|message| CliError::Message(message.to_owned()))?;
            let config =
                config.map_or_else(RenderConfig::default, |version| mneme_doc::RenderConfig {
                    version,
                    ..mneme_doc::RenderConfig {
                        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                        include_entity_metadata: true,
                        max_output_bytes: 8 * 1024 * 1024,
                        max_time_ms: 1_000,
                    }
                });
            let preview = Documents::new(&mut workspace)
                .preview(parse_record(&document)?, revision, config)
                .map_err(document_error)?;
            print(&preview_json(&preview))
        }
        DocumentCmd::Anchors { root, document } => {
            let mut workspace = open(&root)?;
            let anchors = Documents::new(&mut workspace)
                .anchors(parse_record(&document)?)
                .map_err(document_error)?;
            print(&json!({
                "anchors": anchors.iter().map(|anchor| json!({
                    "recordId": anchor.record_id.to_hex(),
                    "source": anchor.source.source.to_hex(),
                    "revision": anchor.source.revision.to_hex(),
                    "span": anchor.span.map(|span| json!({"start": span.start(), "end": span.end()})),
                    "anchor": anchor.anchor,
                    "label": anchor.label,
                })).collect::<Vec<_>>(),
            }))
        }
        DocumentCmd::Extract { root, document } => {
            let mut workspace = open(&root)?;
            let candidates = Documents::new(&mut workspace)
                .extract_proposals(parse_record(&document)?)
                .map_err(document_error)?;
            print(&json!({
                "candidates": candidates.iter().map(|candidate| json!({
                    "document": candidate.document.to_hex(),
                    "originPath": candidate.origin_path,
                    "source": candidate.source.source.to_hex(),
                    "revision": candidate.source.revision.to_hex(),
                    "span": {"start": candidate.span.start(), "end": candidate.span.end()},
                    "text": candidate.text,
                    "occurrences": candidate.occurrences.iter().map(|occurrence| json!({
                        "includingPath": occurrence.including_path,
                        "targetPath": occurrence.target_path,
                        "start": occurrence.directive_span.start(),
                        "end": occurrence.directive_span.end(),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }))
        }
    }
}

fn open(root: &std::path::Path) -> Result<Workspace, CliError> {
    Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(store_error)
}

fn parse_scope(text: &str) -> Result<ScopeId, CliError> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| CliError::Message("scope must be class:local".to_owned()))?;
    let class = ScopeClass::parse(class)
        .ok_or_else(|| CliError::Message(format!("unknown scope class {class}")))?;
    ScopeId::new(class, local).map_err(|message| CliError::Message(message.to_owned()))
}

fn parse_record(text: &str) -> Result<RecordId, CliError> {
    RecordId::from_hex(text).map_err(|message| CliError::Message(message.to_owned()))
}

fn store_error(error: StoreError) -> CliError {
    CliError::Message(error.to_string())
}

fn document_error(error: DocumentError) -> CliError {
    match error {
        DocumentError::Diagnostics(diagnostics) => {
            CliError::Message(render_diagnostics(&diagnostics))
        }
        other => CliError::Message(other.to_string()),
    }
}

fn render_diagnostics(diagnostics: &[Diagnostic]) -> String {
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

fn validated_json(validated: &ValidatedDocument) -> serde_json::Value {
    json!({
        "candidateId": validated.candidate_id,
        "baseRevision": validated.base_revision.to_hex(),
        "documentId": validated.document_id.map(|id| id.to_hex()),
        "path": validated.path,
        "title": validated.title,
        "entity": validated.entity.map(|id| id.to_hex()),
        "sourceDigest": validated.source_digest.to_hex(),
        "valid": validated.valid,
        "anchors": validated.anchors.iter().map(|anchor| json!({
            "anchor": anchor.anchor,
            "label": anchor.label,
            "start": anchor.span.start(),
            "end": anchor.span.end(),
        })).collect::<Vec<_>>(),
        "includes": validated.includes.iter().map(|included| json!({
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
    json!({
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
        "includes": revision.includes.iter().map(|included| json!({
            "path": included.path,
            "source": included.pin.source.to_hex(),
            "revision": included.pin.revision.to_hex(),
            "digest": included.digest.map(ContentDigest::to_hex),
        })).collect::<Vec<_>>(),
        "publications": revision.publications.iter().map(|publication| json!({
            "intentId": publication.intent_id,
            "path": publication.path,
            "state": publication.state.as_str(),
            "observed": publication.observed.map(ContentDigest::to_hex),
            "detail": publication.detail,
        })).collect::<Vec<_>>(),
    })
}

fn preview_json(preview: &PreviewArtifact) -> serde_json::Value {
    json!({
        "document": preview.document.to_hex(),
        "documentRevision": preview.document_revision.to_hex(),
        "workspaceRevision": preview.workspace_revision.to_hex(),
        "generation": preview.generation,
        "path": preview.path,
        "title": preview.title,
        "entity": preview.entity.map(|id| id.to_hex()),
        "source": preview.source.source.to_hex(),
        "sourceRevision": preview.source.revision.to_hex(),
        "sourceDigest": preview.source_digest.map(ContentDigest::to_hex),
        "sourceAvailable": preview.source_available,
        "configVersion": preview.config_version,
        "configFingerprint": preview.config_fingerprint,
        "processorVersion": preview.processor_version,
        "html": preview.html,
        "included": preview.included.iter().map(|included| json!({
            "path": included.path,
            "source": included.pin.source.to_hex(),
            "revision": included.pin.revision.to_hex(),
            "digest": included.digest.map(ContentDigest::to_hex),
        })).collect::<Vec<_>>(),
        "occurrences": preview.occurrences.iter().map(|occurrence| json!({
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

fn diagnostics_json(diagnostics: &[Diagnostic]) -> Vec<serde_json::Value> {
    diagnostics
        .iter()
        .map(|diagnostic| json!({
            "code": diagnostic.code,
            "message": diagnostic.message,
            "line": diagnostic.line,
            "column": diagnostic.column,
            "fatal": diagnostic.fatal,
            "span": diagnostic.span.map(|span| json!({"start": span.start(), "end": span.end()})),
        }))
        .collect()
}

fn print(value: &serde_json::Value) -> Result<ExitCode, CliError> {
    let rendered = serde_json::to_string_pretty(value)
        .map_err(|error| CliError::Message(error.to_string()))?;
    println!("{rendered}");
    Ok(ExitCode::SUCCESS)
}
