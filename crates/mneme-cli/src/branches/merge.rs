//! Fail-closed epistemic branch merge orchestration backed directly by
//! [`mneme_store::Workspace::merge_branch_with_resolutions`].
//!
//! Every merge executes atomically inside `mneme-store`'s `shared_commit_lock()`
//! and a single SQLite `IMMEDIATE` transaction under live erasure/puncture
//! barriers and custody fencing. Silent last-write-wins (LWW) is never
//! performed: every semantic conflict requires an explicit resolution choice
//! (`keep-parent`, `take-branch`, or `mark-disputed`), non-semantic conflict
//! targets are rejected, and live erasure barriers always fail closed.

use super::{
    BranchError, ConflictResolutionAction, MAX_KEY_BYTES, MAX_NAME_BYTES, branch_metadata_json,
    conflict_report_json, resolve_branch_in_scope, validate_bounded_label,
};

/// Request to merge an open copy-on-write branch into its parent workspace.
#[derive(Clone, Debug)]
pub struct MergeRequest {
    pub selector: String,
    pub expected_scope: Option<mneme_core::ScopeId>,
    pub actor: String,
    pub idempotency_key: Option<String>,
    pub resolutions: std::collections::BTreeMap<String, ConflictResolutionAction>,
}

/// Summary of one successfully merged branch.
#[derive(Clone, Debug)]
pub struct MergeSuccess {
    pub branch_id: mneme_store::BranchId,
    pub branch_name: String,
    pub scope: mneme_core::ScopeId,
    pub actor: String,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub sequence: u64,
    pub eligibility_generation: u64,
    pub merged_record_count: u64,
    pub policy: String,
    pub disputed_pairs: Vec<mneme_store::DisputedMergePair>,
    pub resolutions_applied: Vec<(String, ConflictResolutionAction)>,
}

/// Structured fail-closed refusal when conflicts or erasure barriers block a merge.
#[derive(Clone, Debug)]
pub struct MergeConflict {
    pub branch: mneme_store::BranchMetadata,
    pub report: mneme_store::ConflictReport,
    pub unresolved_conflict_ids: Vec<String>,
    pub erasure_blocked: bool,
}

/// Outcome of [`merge_branch`].
#[derive(Clone, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum MergeOutcomeReport {
    Merged(MergeSuccess),
    Conflicted(MergeConflict),
}

impl MergeOutcomeReport {
    /// Whether the merge landed cleanly on parent.
    pub const fn is_merged(&self) -> bool {
        matches!(self, MergeOutcomeReport::Merged(_))
    }
}

/// Merge an open branch fail-closed via upstream atomic
/// [`mneme_store::Workspace::merge_branch_with_resolutions`].
pub fn merge_branch(
    workspace: &mut mneme_store::Workspace,
    request: &MergeRequest,
) -> Result<MergeOutcomeReport, BranchError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let explicit_key = request
        .idempotency_key
        .as_deref()
        .map(|key| validate_bounded_label(key, "idempotency_key", MAX_KEY_BYTES))
        .transpose()?;
    let max_key_len = usize::try_from(MAX_KEY_BYTES)
        .map_err(|_| BranchError::InvalidInput("conflict id max length out of range".to_owned()))?;
    let mut store_resolutions = std::collections::BTreeMap::new();
    let mut resolutions_applied = Vec::with_capacity(request.resolutions.len());
    for (id, action) in &request.resolutions {
        let trimmed = id.trim();
        if trimmed.is_empty()
            || trimmed != id.as_str()
            || trimmed.len() > max_key_len
            || trimmed
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(BranchError::InvalidInput(format!(
                "conflict id {id:?} must be non-empty, trimmed, at most {MAX_KEY_BYTES} bytes, and contain no whitespace or control characters"
            )));
        }
        store_resolutions.insert(trimmed.to_owned(), action.into_store());
        resolutions_applied.push((trimmed.to_owned(), *action));
    }
    let branch = resolve_branch_in_scope(
        workspace,
        &request.selector,
        request.expected_scope.as_ref(),
    )?;
    let outcome = workspace
        .merge_branch_with_resolutions(
            branch.branch_id,
            actor.clone(),
            &store_resolutions,
            explicit_key,
        )
        .map_err(BranchError::Store)?;
    match outcome {
        mneme_store::BranchMergeOutcome::Merged(merged) => Ok(MergeOutcomeReport::Merged(
            success_from_store(&branch, actor, merged, resolutions_applied),
        )),
        mneme_store::BranchMergeOutcome::Conflicted(report) => Ok(MergeOutcomeReport::Conflicted(
            build_conflict_refusal(branch, report, &request.resolutions),
        )),
    }
}

fn success_from_store(
    branch: &mneme_store::BranchMetadata,
    actor: String,
    merged: mneme_store::MergedBranch,
    resolutions_applied: Vec<(String, ConflictResolutionAction)>,
) -> MergeSuccess {
    let policy = match merged.policy {
        mneme_store::MergePolicy::FailOnConflict => "fail-on-conflict",
        mneme_store::MergePolicy::MarkDisputed => "mark-disputed",
    }
    .to_owned();
    MergeSuccess {
        branch_id: merged.branch_id,
        branch_name: branch.name.clone(),
        scope: branch.scope.clone(),
        actor,
        revision: merged.commit.revision,
        sequence: merged.commit.sequence,
        eligibility_generation: merged.commit.eligibility_generation,
        merged_record_count: merged.merged_record_count,
        policy,
        disputed_pairs: merged.disputed_pairs,
        resolutions_applied,
    }
}

fn build_conflict_refusal(
    branch: mneme_store::BranchMetadata,
    report: mneme_store::ConflictReport,
    resolutions: &std::collections::BTreeMap<String, ConflictResolutionAction>,
) -> MergeConflict {
    let erasure_blocked = report.has_erasure_violations();
    let unresolved_conflict_ids: Vec<String> = report
        .conflicts
        .iter()
        .filter_map(|conflict| {
            let id = conflict.conflict_id();
            if !conflict.is_semantic() || !resolutions.contains_key(&id) {
                Some(id)
            } else {
                None
            }
        })
        .collect();
    MergeConflict {
        branch,
        report,
        unresolved_conflict_ids,
        erasure_blocked,
    }
}

/// Serialize a [`MergeOutcomeReport`] as structured JSON.
pub fn merge_json(outcome: &MergeOutcomeReport) -> serde_json::Value {
    match outcome {
        MergeOutcomeReport::Merged(success) => {
            let disputed: Vec<serde_json::Value> = success
                .disputed_pairs
                .iter()
                .map(|pair| {
                    serde_json::json!({
                        "subject": pair.subject.to_hex(),
                        "predicate": pair.predicate,
                        "parentRecordId": pair.parent_record_id.to_hex(),
                        "parentRevisionId": pair.parent_revision_id.to_hex(),
                        "branchRecordId": pair.branch_record_id.to_hex(),
                        "branchRevisionId": pair.branch_revision_id.to_hex(),
                    })
                })
                .collect();
            let applied: Vec<serde_json::Value> = success
                .resolutions_applied
                .iter()
                .map(|(id, action)| {
                    serde_json::json!({
                        "conflictId": id,
                        "action": action.as_str(),
                    })
                })
                .collect();
            serde_json::json!({
                "status": "merged",
                "merged": true,
                "branchId": success.branch_id.to_hex(),
                "branchName": success.branch_name,
                "scope": success.scope.to_string(),
                "actor": success.actor,
                "revision": success.revision.to_hex(),
                "sequence": success.sequence,
                "eligibilityGeneration": success.eligibility_generation,
                "mergedRecordCount": success.merged_record_count,
                "policy": success.policy,
                "disputedPairs": disputed,
                "resolutionsApplied": applied,
            })
        }
        MergeOutcomeReport::Conflicted(conflict) => serde_json::json!({
            "status": "conflicted",
            "merged": false,
            "erasureBlocked": conflict.erasure_blocked,
            "branch": branch_metadata_json(&conflict.branch),
            "unresolvedConflictIds": conflict.unresolved_conflict_ids,
            "report": conflict_report_json(&conflict.report),
        }),
    }
}
