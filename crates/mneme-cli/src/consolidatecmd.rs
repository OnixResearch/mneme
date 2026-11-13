//! One consolidation job over a committed workspace.
//!
//! The adapter commits every generated proposal as a *proposed* assertion with
//! pinned evidence. Nothing here accepts an assertion: acceptance stays with
//! the separate acceptance path, and this command only reports the receipt.

/// Execute one `memory consolidate` command.
pub(crate) fn run(
    root: std::path::PathBuf,
    options: crate::JobOptions,
    limits: &crate::ConsolidationLimits,
) -> Result<std::process::ExitCode, crate::CliError> {
    let crate::JobOptions {
        scope,
        job_key,
        query,
        actor,
    } = options;
    let scope = crate::parse_scope_id(&scope)?;
    let now = crate::now_timestamp()?;
    let mut workspace = crate::open_workspace(&root)?;
    let mut request = mneme_consolidation::adapter::WorkspaceJob::new(
        scope.clone(),
        mneme_memory::Access::Operator,
        mneme_consolidation::adapter::JobRequest {
            actor: &actor,
            job_id: &job_key,
            idempotency_key: &job_key,
            query: &query,
            at: now,
            recorded_at: now,
        },
    );
    request.limits = limits.limits();
    let receipt = mneme_consolidation::adapter::consolidate_workspace(&mut workspace, &request)
        .map_err(|error| crate::CliError::Message(error.detail().to_owned()))?;
    crate::print_json(&receipt_json(&receipt))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// The reported receipt: identity, revision movement, committed proposals and
/// every reviewed input that produced none.
fn receipt_json(receipt: &mneme_consolidation::adapter::WorkspaceReceipt) -> serde_json::Value {
    serde_json::json!({
        "jobId": receipt.job_id,
        "status": status_name(receipt.status),
        "baseRevision": receipt.base_revision.to_hex(),
        "revision": receipt.revision.to_hex(),
        "replayed": receipt.replayed,
        "accepted": false,
        "committed": receipt.committed.iter().map(|proposal| serde_json::json!({
            "proposalId": proposal.proposal_id,
            "assertion": proposal.assertion.to_hex(),
            "assertionRevision": proposal.assertion_revision.to_hex(),
            "evidence": proposal.evidence.to_hex(),
            "evidenceRevision": proposal.evidence_revision.to_hex(),
            "lifecycle": "proposed",
        })).collect::<Vec<_>>(),
        "skipped": receipt.skipped.iter().map(|unit| serde_json::json!({
            "record": unit.key.record_id.to_hex(),
            "revision": unit.key.revision_id.to_hex(),
            "reason": unit.reason,
        })).collect::<Vec<_>>(),
    })
}

/// Stable lower-case job status name.
fn status_name(status: mneme_consolidation::JobStatus) -> &'static str {
    match status {
        mneme_consolidation::JobStatus::Running => "running",
        mneme_consolidation::JobStatus::Complete => "complete",
        mneme_consolidation::JobStatus::Partial => "partial",
        mneme_consolidation::JobStatus::Timeout => "timeout",
        mneme_consolidation::JobStatus::Cancelled => "cancelled",
        mneme_consolidation::JobStatus::Failed => "failed",
    }
}
