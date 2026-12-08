//! Fail-closed epistemic branch merge orchestration with explicit conflict resolution.
//!
//! Unresolved conflicts and live parent erasure/suppression violations ALWAYS
//! fail closed. Silent last-write-wins (LWW) is never performed: every
//! resolution requires an explicit per-conflict action (`keep-parent`,
//! `take-branch`, or `mark-disputed`) backed by attributed audit provenance.

use super::{
    BranchError, ConflictResolutionAction, MAX_KEY_BYTES, MAX_NAME_BYTES, branch_metadata_json,
    conflict_id, conflict_report_json, is_semantic_conflict, resolve_branch_in_scope,
    validate_bounded_label,
};

const RESOLUTION_POLICY: &str = "branch-merge-resolution/v1";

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

/// Merge an open branch fail-closed, enforcing live erasure barriers and explicit
/// per-conflict resolutions.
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
    let branch = resolve_branch_in_scope(
        workspace,
        &request.selector,
        request.expected_scope.as_ref(),
    )?;
    if branch.state != mneme_store::BranchState::Open {
        return Err(BranchError::Conflict(format!(
            "branch {} is already {}",
            branch.name,
            branch.state.as_str()
        )));
    }
    let report = workspace
        .check_branch_conflicts(branch.branch_id)
        .map_err(BranchError::Store)?;
    if report.has_erasure_violations() {
        return Ok(MergeOutcomeReport::Conflicted(build_conflict_refusal(
            branch,
            report,
            &request.resolutions,
        )));
    }
    if request.resolutions.is_empty() {
        return merge_without_resolutions(workspace, branch, actor, explicit_key);
    }
    merge_with_resolutions(
        workspace,
        branch,
        report,
        actor,
        explicit_key,
        &request.resolutions,
    )
}

fn merge_without_resolutions(
    workspace: &mut mneme_store::Workspace,
    branch: mneme_store::BranchMetadata,
    actor: String,
    explicit_key: Option<String>,
) -> Result<MergeOutcomeReport, BranchError> {
    let idem_key = explicit_key.unwrap_or_else(|| {
        format!(
            "branch-merge:{}:{}",
            branch.branch_id.to_hex(),
            branch.head_sequence
        )
    });
    let outcome = workspace
        .merge_branch_as(
            branch.branch_id,
            mneme_store::MergePolicy::FailOnConflict,
            &actor,
            &idem_key,
        )
        .map_err(BranchError::Store)?;
    match outcome {
        mneme_store::MergeOutcome::Merged(merged) => Ok(MergeOutcomeReport::Merged(
            success_from_store(&branch, actor, merged, Vec::new()),
        )),
        mneme_store::MergeOutcome::Conflicted(report) => Ok(MergeOutcomeReport::Conflicted(
            build_conflict_refusal(branch, report, &std::collections::BTreeMap::new()),
        )),
    }
}

struct ResolutionPlan {
    branch_retractions: std::collections::BTreeSet<mneme_core::RecordId>,
    parent_retractions: std::collections::BTreeSet<mneme_core::RecordId>,
    same_id_actions: std::collections::BTreeMap<mneme_core::RecordId, ConflictResolutionAction>,
    has_mark_disputed: bool,
    applied: Vec<(String, ConflictResolutionAction)>,
}

fn merge_with_resolutions(
    workspace: &mut mneme_store::Workspace,
    branch: mneme_store::BranchMetadata,
    report: mneme_store::ConflictReport,
    actor: String,
    explicit_key: Option<String>,
    resolutions: &std::collections::BTreeMap<String, ConflictResolutionAction>,
) -> Result<MergeOutcomeReport, BranchError> {
    let known_ids: std::collections::BTreeSet<String> =
        report.conflicts.iter().map(conflict_id).collect();
    for key in resolutions.keys() {
        if !known_ids.contains(key) {
            return Err(BranchError::InvalidInput(format!(
                "resolution references unknown conflict id {key:?}"
            )));
        }
    }
    let unresolved = unresolved_semantic_ids(&report, resolutions);
    if !unresolved.is_empty() {
        return Ok(MergeOutcomeReport::Conflicted(MergeConflict {
            branch,
            report,
            unresolved_conflict_ids: unresolved,
            erasure_blocked: false,
        }));
    }
    let plan = build_resolution_plan(&report, resolutions)?;
    if !plan.same_id_actions.is_empty() {
        return execute_same_id_merge(workspace, branch, actor, explicit_key, &plan);
    }
    if plan.branch_retractions.is_empty() && plan.parent_retractions.is_empty() {
        let policy = if plan.has_mark_disputed {
            mneme_store::MergePolicy::MarkDisputed
        } else {
            mneme_store::MergePolicy::FailOnConflict
        };
        return finish_native_merge(workspace, branch, actor, explicit_key, policy, plan.applied);
    }
    execute_distinct_id_resolutions(workspace, branch, actor, explicit_key, plan)
}

fn unresolved_semantic_ids(
    report: &mneme_store::ConflictReport,
    resolutions: &std::collections::BTreeMap<String, ConflictResolutionAction>,
) -> Vec<String> {
    report
        .conflicts
        .iter()
        .filter(|conflict| is_semantic_conflict(conflict))
        .map(conflict_id)
        .filter(|id| !resolutions.contains_key(id))
        .collect()
}

fn build_resolution_plan(
    report: &mneme_store::ConflictReport,
    resolutions: &std::collections::BTreeMap<String, ConflictResolutionAction>,
) -> Result<ResolutionPlan, BranchError> {
    let mut plan = ResolutionPlan {
        branch_retractions: std::collections::BTreeSet::new(),
        parent_retractions: std::collections::BTreeSet::new(),
        same_id_actions: std::collections::BTreeMap::new(),
        has_mark_disputed: false,
        applied: Vec::with_capacity(resolutions.len()),
    };
    let mut branch_choice: std::collections::BTreeMap<
        mneme_core::RecordId,
        ConflictResolutionAction,
    > = std::collections::BTreeMap::new();

    for conflict in &report.conflicts {
        let id = conflict_id(conflict);
        let Some(&action) = resolutions.get(&id) else {
            continue;
        };
        match conflict {
            mneme_store::BranchConflict::SuppressedRecord { .. }
            | mneme_store::BranchConflict::InvalidatedReference { .. } => {
                return Err(BranchError::Conflict(format!(
                    "conflict {id} is an erasure barrier violation and cannot be overridden"
                )));
            }
            mneme_store::BranchConflict::CompetingAssertion {
                parent_record_id,
                branch_record_id,
                ..
            } => {
                if let Some(&prev) = branch_choice.get(branch_record_id)
                    && prev != action
                {
                    return Err(BranchError::InvalidInput(format!(
                        "contradictory resolutions ({} vs {}) for branch record {}",
                        prev.as_str(),
                        action.as_str(),
                        branch_record_id.to_hex()
                    )));
                }
                branch_choice.insert(*branch_record_id, action);
                if parent_record_id == branch_record_id {
                    if action == ConflictResolutionAction::MarkDisputed {
                        plan.has_mark_disputed = true;
                    } else {
                        plan.same_id_actions.insert(*branch_record_id, action);
                    }
                } else {
                    match action {
                        ConflictResolutionAction::KeepParent => {
                            plan.branch_retractions.insert(*branch_record_id);
                        }
                        ConflictResolutionAction::TakeBranch => {
                            plan.parent_retractions.insert(*parent_record_id);
                        }
                        ConflictResolutionAction::MarkDisputed => {
                            plan.has_mark_disputed = true;
                        }
                    }
                }
                plan.applied.push((id, action));
            }
            mneme_store::BranchConflict::ConcurrentRecordEdit { record_id, .. } => {
                if action == ConflictResolutionAction::MarkDisputed {
                    return Err(BranchError::InvalidInput(format!(
                        "mark-disputed is only valid for competing assertions, not concurrent record edit {id}"
                    )));
                }
                plan.same_id_actions.insert(*record_id, action);
                plan.applied.push((id, action));
            }
            mneme_store::BranchConflict::StaleBase { .. }
            | mneme_store::BranchConflict::BarrierAdvanced { .. } => {
                plan.applied.push((id, action));
            }
        }
    }
    Ok(plan)
}

fn execute_distinct_id_resolutions(
    workspace: &mut mneme_store::Workspace,
    branch: mneme_store::BranchMetadata,
    actor: String,
    explicit_key: Option<String>,
    plan: ResolutionPlan,
) -> Result<MergeOutcomeReport, BranchError> {
    if !plan.branch_retractions.is_empty() {
        retract_on_branch(workspace, &branch, &actor, &plan.branch_retractions)?;
    }
    if !plan.parent_retractions.is_empty() {
        retract_on_parent(workspace, &branch, &actor, &plan.parent_retractions)?;
    }
    let updated_report = workspace
        .check_branch_conflicts(branch.branch_id)
        .map_err(BranchError::Store)?;
    if updated_report.has_erasure_violations() {
        return Ok(MergeOutcomeReport::Conflicted(build_conflict_refusal(
            branch,
            updated_report,
            &std::collections::BTreeMap::new(),
        )));
    }
    if !plan.has_mark_disputed {
        let rebase_outcome = workspace
            .rebase_branch(branch.branch_id)
            .map_err(BranchError::Store)?;
        if let mneme_store::RebaseOutcome::Conflicted(refused) = rebase_outcome {
            return Ok(MergeOutcomeReport::Conflicted(build_conflict_refusal(
                branch,
                refused,
                &std::collections::BTreeMap::new(),
            )));
        }
    }
    let refreshed = workspace
        .branch(branch.branch_id)
        .map_err(BranchError::Store)?
        .unwrap_or(branch);
    let policy = if plan.has_mark_disputed {
        mneme_store::MergePolicy::MarkDisputed
    } else {
        mneme_store::MergePolicy::FailOnConflict
    };
    finish_native_merge(
        workspace,
        refreshed,
        actor,
        explicit_key,
        policy,
        plan.applied,
    )
}

fn retract_on_branch(
    workspace: &mut mneme_store::Workspace,
    branch: &mneme_store::BranchMetadata,
    actor: &str,
    targets: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> Result<(), BranchError> {
    let snapshot = workspace
        .branch_snapshot(branch.branch_id)
        .map_err(BranchError::Store)?;
    let mut records = Vec::with_capacity(targets.len().saturating_mul(2));
    for &target_id in targets {
        let Some(latest) = snapshot.get(target_id) else {
            return Err(BranchError::NotFound(format!(
                "branch assertion {} no longer exists in branch snapshot",
                target_id.to_hex()
            )));
        };
        let decision_id = fresh_record_id()?;
        let decision_rev = fresh_revision_id()?;
        let retracted_rev = fresh_revision_id()?;
        let rationale = format!(
            "explicit keep-parent resolution while merging branch {}",
            branch.name
        );
        records.push(mneme_memory::build_decision(
            decision_id,
            decision_rev,
            &branch.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Retraction,
                target: target_id,
                actor,
                policy: RESOLUTION_POLICY,
                input_revision: branch.base_revision,
                outcome: "retracted",
                rationale: &rationale,
                evidence: &[],
                related: &[],
            },
        ));
        records.push(mneme_memory::build_assertion_revision(
            latest,
            retracted_rev,
            mneme_core::Lifecycle::Retracted,
            mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
            None,
        ));
    }
    let idem_key = format!(
        "branch-keep-parent:{}:{}",
        branch.branch_id.to_hex(),
        fresh_hex_nonce()?
    );
    workspace
        .commit_on_branch(
            branch.branch_id,
            mneme_store::BranchCommitCommand {
                actor: actor.to_owned(),
                idempotency_key: idem_key,
                records,
                source_blobs: Vec::new(),
            },
        )
        .map_err(BranchError::Store)?;
    Ok(())
}

fn retract_on_parent(
    workspace: &mut mneme_store::Workspace,
    branch: &mneme_store::BranchMetadata,
    actor: &str,
    targets: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> Result<(), BranchError> {
    let parent_rev = workspace.current_revision().map_err(BranchError::Store)?;
    let mut records = Vec::with_capacity(targets.len().saturating_mul(2));
    for &target_id in targets {
        let Some(latest) = workspace
            .current_record(target_id)
            .map_err(BranchError::Store)?
        else {
            return Err(BranchError::NotFound(format!(
                "parent assertion {} no longer exists on parent head",
                target_id.to_hex()
            )));
        };
        let decision_id = fresh_record_id()?;
        let decision_rev = fresh_revision_id()?;
        let retracted_rev = fresh_revision_id()?;
        let rationale = format!(
            "explicit take-branch resolution while merging branch {}",
            branch.name
        );
        records.push(mneme_memory::build_decision(
            decision_id,
            decision_rev,
            &branch.scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Retraction,
                target: target_id,
                actor,
                policy: RESOLUTION_POLICY,
                input_revision: parent_rev,
                outcome: "retracted",
                rationale: &rationale,
                evidence: &[],
                related: &[],
            },
        ));
        records.push(mneme_memory::build_assertion_revision(
            &latest,
            retracted_rev,
            mneme_core::Lifecycle::Retracted,
            mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
            None,
        ));
    }
    let idem_key = format!(
        "branch-take-branch:{}:{}",
        branch.branch_id.to_hex(),
        fresh_hex_nonce()?
    );
    let mut engine = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    engine
        .commit_at_base(
            mneme_memory::Batch {
                actor: actor.to_owned(),
                scope: branch.scope.clone(),
                idempotency_key: idem_key,
                records,
                source_blobs: Vec::new(),
                publications: Vec::new(),
            },
            parent_rev,
        )
        .map_err(BranchError::Memory)?;
    Ok(())
}

fn execute_same_id_merge(
    workspace: &mut mneme_store::Workspace,
    branch: mneme_store::BranchMetadata,
    actor: String,
    explicit_key: Option<String>,
    plan: &ResolutionPlan,
) -> Result<MergeOutcomeReport, BranchError> {
    if !plan.branch_retractions.is_empty() {
        retract_on_branch(workspace, &branch, &actor, &plan.branch_retractions)?;
    }
    if !plan.parent_retractions.is_empty() {
        retract_on_parent(workspace, &branch, &actor, &plan.parent_retractions)?;
    }
    let diff = workspace
        .diff_branch(branch.branch_id)
        .map_err(BranchError::Store)?;
    let report = workspace
        .check_branch_conflicts(branch.branch_id)
        .map_err(BranchError::Store)?;
    if report.has_erasure_violations() {
        return Ok(MergeOutcomeReport::Conflicted(build_conflict_refusal(
            branch,
            report,
            &std::collections::BTreeMap::new(),
        )));
    }
    let parent_snapshot = workspace.snapshot().map_err(BranchError::Store)?;
    let parent_by_id: std::collections::BTreeMap<
        mneme_core::RecordId,
        &mneme_core::RecordEnvelope,
    > = parent_snapshot
        .records
        .iter()
        .map(|record| (record.record_id, record))
        .collect();
    let mut drafts = Vec::new();
    let mut source_blobs = Vec::new();
    let mut seen_digests = std::collections::BTreeSet::new();
    let branch_records: Vec<&mneme_core::RecordEnvelope> = diff
        .added
        .iter()
        .chain(diff.updated.iter().map(|entry| &entry.branch))
        .chain(diff.retracted.iter().map(|entry| &entry.branch))
        .collect();
    for record in branch_records {
        if plan.same_id_actions.get(&record.record_id)
            == Some(&ConflictResolutionAction::KeepParent)
        {
            continue;
        }
        let predecessor = parent_by_id.get(&record.record_id).map(|p| p.revision_id);
        let mut payload = record.payload.clone();
        payload.set_envelope_extra_parents(std::collections::BTreeSet::new());
        let needs_fresh = predecessor != record.predecessor
            || !record.payload.envelope_extra_parents().is_empty();
        let revision_id = if needs_fresh {
            fresh_revision_id()?
        } else {
            record.revision_id
        };
        if record.kind == mneme_core::RecordKind::SourceRevision
            && let Some((digest, media_type)) = retained_source_info(record)
            && seen_digests.insert(digest)
        {
            let bytes = workspace
                .branch_source_bytes(branch.branch_id, digest)
                .map_err(BranchError::Store)?;
            source_blobs.push(mneme_store::SourceBlobDraft::inline(bytes, media_type));
        }
        drafts.push(mneme_store::RecordDraft {
            schema_version: record.schema_version,
            kind: record.kind,
            record_id: record.record_id,
            revision_id,
            predecessor,
            scope: record.scope.clone(),
            payload,
        });
    }
    let merged_record_count = super::slice_count(&drafts);
    let idem_key = explicit_key.unwrap_or_else(|| {
        format!(
            "branch-merge-resolved:{}:{}",
            branch.branch_id.to_hex(),
            branch.head_sequence
        )
    });
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: parent_snapshot.revision,
            actor: actor.clone(),
            scope: branch.scope.clone(),
            idempotency_key: idem_key,
            records: drafts,
            source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(BranchError::Store)?;
    let _deleted = workspace
        .delete_branch(branch.branch_id)
        .map_err(BranchError::Store)?;
    Ok(MergeOutcomeReport::Merged(MergeSuccess {
        branch_id: branch.branch_id,
        branch_name: branch.name,
        scope: branch.scope,
        actor,
        revision: outcome.revision,
        sequence: outcome.sequence,
        eligibility_generation: outcome.eligibility_generation,
        merged_record_count,
        policy: "explicit-resolution".to_owned(),
        disputed_pairs: Vec::new(),
        resolutions_applied: plan.applied.clone(),
    }))
}

fn finish_native_merge(
    workspace: &mut mneme_store::Workspace,
    branch: mneme_store::BranchMetadata,
    actor: String,
    explicit_key: Option<String>,
    policy: mneme_store::MergePolicy,
    applied: Vec<(String, ConflictResolutionAction)>,
) -> Result<MergeOutcomeReport, BranchError> {
    let idem_key = explicit_key.unwrap_or_else(|| {
        format!(
            "branch-merge:{}:{}",
            branch.branch_id.to_hex(),
            branch.head_sequence
        )
    });
    let outcome = workspace
        .merge_branch_as(branch.branch_id, policy, &actor, &idem_key)
        .map_err(BranchError::Store)?;
    match outcome {
        mneme_store::MergeOutcome::Merged(merged) => Ok(MergeOutcomeReport::Merged(
            success_from_store(&branch, actor, merged, applied),
        )),
        mneme_store::MergeOutcome::Conflicted(report) => Ok(MergeOutcomeReport::Conflicted(
            build_conflict_refusal(branch, report, &std::collections::BTreeMap::new()),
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
        .map(conflict_id)
        .filter(|id| !resolutions.contains_key(id))
        .collect();
    MergeConflict {
        branch,
        report,
        unresolved_conflict_ids,
        erasure_blocked,
    }
}

fn retained_source_info(
    record: &mneme_core::RecordEnvelope,
) -> Option<(mneme_core::ContentDigest, mneme_core::Symbol)> {
    let path = mneme_core::Path::root();
    let content = record.payload.get("content")?;
    let parsed = mneme_core::SourceContent::from_value(content, &path).ok()?;
    match parsed {
        mneme_core::SourceContent::Retained(retained) => {
            Some((retained.digest(), retained.media_type().clone()))
        }
        mneme_core::SourceContent::Unavailable { .. } => None,
    }
}

fn fresh_bytes() -> Result<[u8; 16], BranchError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| {
        BranchError::InvalidInput(format!("failed to generate identifier entropy: {error}"))
    })?;
    Ok(bytes)
}

fn fresh_record_id() -> Result<mneme_core::RecordId, BranchError> {
    Ok(mneme_core::RecordId::from_bytes(fresh_bytes()?))
}

fn fresh_revision_id() -> Result<mneme_core::RevisionId, BranchError> {
    Ok(mneme_core::RevisionId::from_bytes(fresh_bytes()?))
}

fn fresh_hex_nonce() -> Result<String, BranchError> {
    let bytes = fresh_bytes()?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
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
