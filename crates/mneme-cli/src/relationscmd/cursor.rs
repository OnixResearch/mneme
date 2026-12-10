//! Tier 4 standalone incremental revision-cursor persistence (`OnixResearch/mneme#82`).
//!
//! Stores a content-free revision cursor beside a `mneme_store::JobClaim` (or reads it
//! read-only during `--dry-run`) and computes the exact set of changed documents and
//! entities in `(previous_cursor, base_revision]` via `Workspace::revision_delta`.

use super::extract::{DocumentInput, IncrementalFilter};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CursorState {
    pub(crate) scope: String,
    pub(crate) last_revision: String,
    pub(crate) last_sequence: u64,
    pub(crate) documents_processed: usize,
}

/// Active cursor session for an incremental discovery/curation pass.
pub(crate) struct IncrementalSession {
    claim: Option<mneme_store::JobClaim>,
    pub(crate) previous_cursor: Option<mneme_core::WorkspaceRevisionId>,
    pub(crate) filter: Option<IncrementalFilter>,
    pub(crate) changed_documents: usize,
    pub(crate) skipped_documents: usize,
    pub(crate) replayed_noop: bool,
    pub(crate) fallback_reason: Option<&'static str>,
}

/// Inputs for opening or inspecting a revision cursor.
#[derive(Clone, Copy)]
pub(crate) struct CursorRequest<'a> {
    pub(crate) job_id: &'a str,
    pub(crate) base_revision: mneme_core::WorkspaceRevisionId,
    pub(crate) dry_run: bool,
    pub(crate) reset_cursor: bool,
}

impl IncrementalSession {
    /// Open (or read-only inspect) the revision cursor for `request.job_id` and compute
    /// the delta filter against `request.base_revision`.
    pub(crate) fn open(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
        request: CursorRequest<'_>,
        documents: &[DocumentInput],
    ) -> Result<Self, crate::CliError> {
        let CursorRequest {
            job_id,
            base_revision,
            dry_run,
            reset_cursor,
        } = request;
        let (claim, saved_bytes) = if dry_run {
            let bytes = workspace
                .job_progress(job_id.as_bytes())
                .map_err(store_error)?;
            (None, bytes)
        } else {
            let claim = workspace
                .claim_job(job_id.as_bytes(), scope.to_string().as_bytes())
                .map_err(store_error)?;
            let bytes = claim.load_progress().map_err(store_error)?;
            (Some(claim), bytes)
        };

        let previous_cursor = if reset_cursor {
            None
        } else {
            parse_saved_revision(saved_bytes.as_deref())?
        };

        let Some(prev_rev) = previous_cursor else {
            return Ok(Self {
                claim,
                previous_cursor: None,
                filter: None,
                changed_documents: documents.len(),
                skipped_documents: 0,
                replayed_noop: false,
                fallback_reason: None,
            });
        };

        if prev_rev == base_revision {
            return Ok(Self {
                claim,
                previous_cursor: Some(prev_rev),
                filter: Some(IncrementalFilter::default()),
                changed_documents: 0,
                skipped_documents: documents.len(),
                replayed_noop: true,
                fallback_reason: None,
            });
        }

        match workspace.revision_delta(prev_rev, base_revision, None) {
            Ok(delta) => {
                let filter = build_delta_filter(scope, &delta, documents);
                let changed_documents = documents
                    .iter()
                    .filter(|doc| filter.changed_documents.contains(&doc.document_id))
                    .count();
                let skipped_documents = documents.len().saturating_sub(changed_documents);
                let replayed_noop = changed_documents == 0 && filter.changed_entities.is_empty();
                Ok(Self {
                    claim,
                    previous_cursor: Some(prev_rev),
                    filter: Some(filter),
                    changed_documents,
                    skipped_documents,
                    replayed_noop,
                    fallback_reason: None,
                })
            }
            Err(_) => Ok(Self {
                claim,
                previous_cursor: Some(prev_rev),
                filter: None,
                changed_documents: documents.len(),
                skipped_documents: 0,
                replayed_noop: false,
                fallback_reason: Some("cursor-revision-unavailable-full-scan"),
            }),
        }
    }

    /// Persist `new_revision` as the cursor when this run is not a dry run.
    pub(crate) fn save(
        &self,
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
        new_revision: mneme_core::WorkspaceRevisionId,
    ) -> Result<(), crate::CliError> {
        let Some(claim) = self.claim.as_ref() else {
            return Ok(());
        };
        let last_sequence = workspace.current_sequence().map_err(store_error)?;
        let state = CursorState {
            scope: scope.to_string(),
            last_revision: new_revision.to_hex(),
            last_sequence,
            documents_processed: self.changed_documents,
        };
        let bytes = serde_json::to_vec(&state)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        claim.save_progress(&bytes).map_err(store_error)
    }

    /// JSON metadata describing incremental cursor state for CLI reports.
    #[must_use]
    pub(crate) fn to_json(&self, new_cursor: mneme_core::WorkspaceRevisionId) -> serde_json::Value {
        serde_json::json!({
            "enabled": true,
            "previousCursor": self.previous_cursor.map(|rev| rev.to_hex()),
            "newCursor": new_cursor.to_hex(),
            "changedDocuments": self.changed_documents,
            "skippedDocuments": self.skipped_documents,
            "replayedNoop": self.replayed_noop,
            "fallback": self.fallback_reason,
        })
    }
}

fn parse_saved_revision(
    saved: Option<&[u8]>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, crate::CliError> {
    let Some(bytes) = saved else {
        return Ok(None);
    };
    let state: CursorState = serde_json::from_slice(bytes).map_err(|error| {
        crate::CliError::Message(format!("corrupt discovery cursor state: {error}"))
    })?;
    let rev = mneme_core::WorkspaceRevisionId::from_hex(&state.last_revision).map_err(|error| {
        crate::CliError::Message(format!("invalid cursor revision hex: {error}"))
    })?;
    Ok(Some(rev))
}

fn build_delta_filter(
    scope: &mneme_core::ScopeId,
    delta: &mneme_store::RevisionDelta,
    documents: &[DocumentInput],
) -> IncrementalFilter {
    let mut changed_documents = std::collections::BTreeSet::new();
    let mut changed_sources = std::collections::BTreeSet::new();
    let mut changed_entities = std::collections::BTreeSet::new();

    for record in &delta.added {
        if &record.scope != scope {
            continue;
        }
        match record.kind {
            mneme_core::RecordKind::Document => {
                changed_documents.insert(record.record_id);
            }
            mneme_core::RecordKind::SourceRevision => {
                changed_sources.insert(record.record_id);
            }
            mneme_core::RecordKind::Entity => {
                let entity_type = record
                    .payload
                    .get("entity-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str)
                    .unwrap_or("");
                if !matches!(
                    entity_type,
                    "author" | "repo" | "paper" | "external_document" | "external_entity"
                ) {
                    changed_entities.insert(record.record_id);
                }
            }
            _ => {}
        }
    }

    if !changed_sources.is_empty() {
        for doc in documents {
            if let Some(src_id) = doc.source_revision_id
                && changed_sources.contains(&src_id)
            {
                changed_documents.insert(doc.document_id);
            }
        }
    }

    IncrementalFilter {
        changed_documents,
        changed_entities,
    }
}

fn store_error(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
