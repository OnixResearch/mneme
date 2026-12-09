//! Copy-on-write epistemic memory branch operations and Memory PR serialization.
//!
//! Shared by the `mneme branch` CLI subcommands, `mneme agent mcp` stdio server,
//! and the persistent `mnemed` daemon (`Unix` / `HTTP` / `Iroh` MCP transports).
//! Every operation enforces live parent erasure barriers, fail-closed conflict
//! handling (never silent LWW), scope containment, and bounded output limits.

pub mod mcp;
pub mod merge;

/// Default maximum number of branches returned by listing calls.
pub const DEFAULT_LIST_LIMIT: u32 = 64;
/// Hard ceiling on branches returned in one listing call.
pub const MAX_LIST_LIMIT: u32 = 256;
/// Default maximum diff records emitted per category (`added`, `updated`, `retracted`).
pub const DEFAULT_DIFF_LIMIT: u32 = 128;
/// Hard ceiling on diff records emitted per category.
pub const MAX_DIFF_LIMIT: u32 = 256;
/// Hard ceiling on conflicts emitted in one report.
pub const MAX_CONFLICTS_REPORTED: u32 = 256;
/// Hard ceiling on blast-radius entries emitted in one report.
pub const MAX_BLAST_RADIUS_REPORTED: u32 = 256;
/// Maximum byte length for branch names and actor names.
pub const MAX_NAME_BYTES: u32 = 128;
/// Maximum byte length for optional purpose or abort reason metadata.
pub const MAX_TEXT_BYTES: u32 = 1024;
/// Maximum serialized byte size of one MCP branch tool response.
pub const MAX_MCP_RESPONSE_BYTES: u64 = 262_144;
/// Maximum byte length for a request identifier or idempotency key.
pub const MAX_KEY_BYTES: u32 = 256;
/// Default actor label when CLI callers omit `--actor`.
pub const DEFAULT_ACTOR: &str = "local-operator";

/// Whether branch listing includes already-merged branches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum IncludeClosed {
    /// Return only active `open` branches.
    OpenOnly,
    /// Return both `open` and `merged` branches.
    All,
}

/// Explicit resolution action for one typed branch conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ConflictResolutionAction {
    /// Keep the parent workspace's claim/record and explicitly retract/skip the branch's competing record.
    KeepParent,
    /// Accept the branch's claim/record and explicitly retract/supersede the parent's competing record.
    TakeBranch,
    /// Land both competing assertions as `Lifecycle::Disputed` with full preserved provenance.
    MarkDisputed,
}

impl ConflictResolutionAction {
    /// Canonical lowercase CLI/MCP symbol.
    pub const fn as_str(self) -> &'static str {
        match self {
            ConflictResolutionAction::KeepParent => "keep-parent",
            ConflictResolutionAction::TakeBranch => "take-branch",
            ConflictResolutionAction::MarkDisputed => "mark-disputed",
        }
    }

    /// Parse a canonical action string.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "keep-parent" => Some(ConflictResolutionAction::KeepParent),
            "take-branch" => Some(ConflictResolutionAction::TakeBranch),
            "mark-disputed" => Some(ConflictResolutionAction::MarkDisputed),
            _ => None,
        }
    }

    /// Convert to upstream [`mneme_store::ConflictChoice`].
    pub const fn into_store(self) -> mneme_store::ConflictChoice {
        match self {
            ConflictResolutionAction::KeepParent => mneme_store::ConflictChoice::KeepParent,
            ConflictResolutionAction::TakeBranch => mneme_store::ConflictChoice::TakeBranch,
            ConflictResolutionAction::MarkDisputed => mneme_store::ConflictChoice::MarkDisputed,
        }
    }
}

/// Parse one `<conflict-id>=<keep-parent|take-branch|mark-disputed>` CLI specification.
pub fn parse_resolution_spec(spec: &str) -> Result<(String, ConflictResolutionAction), String> {
    let Some((raw_id, raw_action)) = spec.split_once('=') else {
        return Err(format!(
            "invalid --resolution {spec:?}; expected <conflict-id>=<keep-parent|take-branch|mark-disputed>"
        ));
    };
    let id = raw_id.trim();
    let max_len = usize::try_from(MAX_KEY_BYTES)
        .map_err(|_| "conflict id max length out of range".to_owned())?;
    if id.is_empty()
        || id.len() > max_len
        || id.chars().any(char::is_whitespace)
        || id.chars().any(char::is_control)
    {
        return Err(format!(
            "invalid conflict id {raw_id:?} in --resolution {spec:?}; must be non-empty, at most {MAX_KEY_BYTES} bytes, and contain no whitespace or control characters"
        ));
    }
    let action = ConflictResolutionAction::parse(raw_action.trim()).ok_or_else(|| {
        format!(
            "invalid resolution action {raw_action:?}; expected keep-parent, take-branch, or mark-disputed"
        )
    })?;
    Ok((id.to_owned(), action))
}

/// Deterministic, canonical identifier for one typed [`mneme_store::BranchConflict`].
pub fn conflict_id(conflict: &mneme_store::BranchConflict) -> String {
    conflict.conflict_id()
}

/// Whether `conflict` is a semantic data conflict that requires explicit resolution.
pub fn is_semantic_conflict(conflict: &mneme_store::BranchConflict) -> bool {
    conflict.is_semantic()
}

/// Structured error returned by branch operations.
#[derive(Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum BranchError {
    InvalidInput(String),
    NotFound(String),
    Denied(String),
    Conflict(String),
    Limit(String),
    Store(mneme_store::Failure),
    Memory(mneme_memory::EvidenceError),
}

impl std::fmt::Display for BranchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BranchError::InvalidInput(msg)
            | BranchError::NotFound(msg)
            | BranchError::Denied(msg)
            | BranchError::Conflict(msg)
            | BranchError::Limit(msg) => formatter.write_str(msg),
            BranchError::Store(err) => write!(formatter, "{err}"),
            BranchError::Memory(err) => write!(formatter, "{err}"),
        }
    }
}

impl BranchError {
    /// Convert into an API error preserving error classes cleanly.
    pub fn into_api_error(self) -> mneme_api::ApiError {
        match self {
            BranchError::InvalidInput(msg) => mneme_api::ApiError::invalid(msg),
            BranchError::NotFound(_) => mneme_api::ApiError::missing(),
            BranchError::Denied(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Denied, msg)
            }
            BranchError::Conflict(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Conflict, msg)
            }
            BranchError::Limit(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, msg)
            }
            BranchError::Store(err) => mneme_api::ApiError::from_store(err),
            BranchError::Memory(err) => mneme_api::ApiError::from_memory(err),
        }
    }
}

/// Request to create a copy-on-write memory branch.
#[derive(Clone, Debug)]
pub struct CreateRequest {
    pub scope: mneme_core::ScopeId,
    pub name: String,
    pub base_revision: Option<mneme_core::WorkspaceRevisionId>,
    pub actor: String,
    pub purpose: Option<String>,
}

/// Result of creating a copy-on-write memory branch.
#[derive(Clone, Debug)]
pub struct CreateOutput {
    pub branch: mneme_store::BranchMetadata,
    pub actor: String,
    pub purpose: Option<String>,
}

/// Request to list branches.
#[derive(Clone, Debug)]
pub struct ListRequest {
    pub scope: Option<mneme_core::ScopeId>,
    pub include_closed: IncludeClosed,
    pub limit: u32,
}

/// Bounded list of branches.
#[derive(Clone, Debug)]
pub struct ListOutput {
    pub branches: Vec<mneme_store::BranchMetadata>,
    pub total_count: u64,
    pub truncated: bool,
}

/// Request to inspect one branch.
#[derive(Clone, Debug)]
pub struct InspectRequest {
    pub selector: String,
    pub expected_scope: Option<mneme_core::ScopeId>,
}

/// Summary inspection of one branch.
#[derive(Clone, Debug)]
pub struct InspectOutput {
    pub branch: mneme_store::BranchMetadata,
    pub eligibility_generation: u64,
    pub snapshot_record_count: u64,
    pub suppressed_branch_record_count: u64,
    pub added_count: u64,
    pub updated_count: u64,
    pub retracted_count: u64,
    pub conflict_count: u64,
    pub has_erasure_violations: bool,
    pub blast_radius_count: u64,
}

/// Request to compute a typed Memory PR diff and conflict report for one branch.
#[derive(Clone, Debug)]
pub struct DiffRequest {
    pub selector: String,
    pub expected_scope: Option<mneme_core::ScopeId>,
    pub max_entries: u32,
}

/// Full typed Memory PR diff plus live parent conflict and blast-radius report.
#[derive(Clone, Debug)]
pub struct DiffOutput {
    pub branch: mneme_store::BranchMetadata,
    pub suppressed_branch_record_count: u64,
    pub diff: mneme_store::BranchDiff,
    pub conflicts: mneme_store::ConflictReport,
    pub max_entries: u32,
}

/// Request to rebase an open branch onto current parent head.
#[derive(Clone, Debug)]
pub struct RebaseRequest {
    pub selector: String,
    pub expected_scope: Option<mneme_core::ScopeId>,
    pub actor: String,
}

/// Outcome of rebasing a branch.
#[derive(Clone, Debug)]
pub struct RebaseOutput {
    pub branch_id: mneme_store::BranchId,
    pub branch_name: String,
    pub scope: mneme_core::ScopeId,
    pub actor: String,
    pub outcome: mneme_store::RebaseOutcome,
}

/// Request to abort and delete an open branch.
#[derive(Clone, Debug)]
pub struct AbortRequest {
    pub selector: String,
    pub expected_scope: Option<mneme_core::ScopeId>,
    pub actor: String,
    pub reason: Option<String>,
}

/// Outcome of aborting a branch.
#[derive(Clone, Debug)]
pub struct AbortOutput {
    pub branch: mneme_store::BranchMetadata,
    pub actor: String,
    pub reason: Option<String>,
}

/// Validate a non-empty bounded identifier string (name or actor).
pub fn validate_bounded_label(
    value: &str,
    field: &str,
    max_bytes: u32,
) -> Result<String, BranchError> {
    let trimmed = value.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| BranchError::InvalidInput(format!("{field} max length out of range")))?;
    if trimmed.is_empty()
        || trimmed != value
        || trimmed.len() > max_len
        || trimmed.chars().any(char::is_control)
    {
        return Err(BranchError::InvalidInput(format!(
            "{field} must be non-empty, trimmed, at most {max_bytes} bytes, and contain no control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Validate optional free-form text (purpose or reason).
pub fn validate_optional_text(
    value: Option<&str>,
    field: &str,
    max_bytes: u32,
) -> Result<Option<String>, BranchError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| BranchError::InvalidInput(format!("{field} max length out of range")))?;
    if trimmed.is_empty()
        || trimmed.len() > max_len
        || trimmed
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(BranchError::InvalidInput(format!(
            "{field} must be non-empty, at most {max_bytes} bytes, and contain no control characters"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Resolve one branch by 32-hex `BranchId` or exact name.
pub fn resolve_branch(
    workspace: &mneme_store::Workspace,
    selector: &str,
) -> Result<mneme_store::BranchMetadata, BranchError> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return Err(BranchError::InvalidInput(
            "branch selector must not be empty".to_owned(),
        ));
    }
    if let Some(id) = mneme_store::BranchId::from_hex(trimmed)
        && let Some(found) = workspace.branch(id).map_err(BranchError::Store)?
    {
        return Ok(found);
    }
    workspace
        .branch_by_name(trimmed)
        .map_err(BranchError::Store)?
        .ok_or_else(|| BranchError::NotFound(format!("branch {trimmed:?} does not exist")))
}

/// Resolve one branch and enforce strict scope containment when `expected_scope` is set.
///
/// When `expected_scope` is provided, name lookup uses
/// [`mneme_store::Workspace::branch_by_name_in_scope`] so identically named
/// branches in different scopes never collide or leak existence across scopes.
/// A branch belonging to another scope is reported identically to a missing
/// branch, preventing cross-scope existence probing.
pub fn resolve_branch_in_scope(
    workspace: &mneme_store::Workspace,
    selector: &str,
    expected_scope: Option<&mneme_core::ScopeId>,
) -> Result<mneme_store::BranchMetadata, BranchError> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return Err(BranchError::InvalidInput(
            "branch selector must not be empty".to_owned(),
        ));
    }
    let not_found = || match expected_scope {
        Some(scope) => BranchError::NotFound(format!(
            "branch {trimmed:?} does not exist in scope {scope}"
        )),
        None => BranchError::NotFound(format!("branch {trimmed:?} does not exist")),
    };
    if let Some(id) = mneme_store::BranchId::from_hex(trimmed)
        && let Some(found) = workspace.branch(id).map_err(BranchError::Store)?
        && expected_scope.is_none_or(|scope| &found.scope == scope)
    {
        return Ok(found);
    }
    match expected_scope {
        Some(scope) => workspace
            .branch_by_name_in_scope(scope, trimmed)
            .map_err(BranchError::Store)?
            .ok_or_else(not_found),
        None => workspace
            .branch_by_name(trimmed)
            .map_err(BranchError::Store)?
            .ok_or_else(not_found),
    }
}

/// Create a new copy-on-write memory branch anchored at `base_revision` (or current head).
pub fn create_branch(
    workspace: &mut mneme_store::Workspace,
    request: &CreateRequest,
) -> Result<CreateOutput, BranchError> {
    let name = validate_bounded_label(&request.name, "branch name", MAX_NAME_BYTES)?;
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let purpose = validate_optional_text(request.purpose.as_deref(), "purpose", MAX_TEXT_BYTES)?;
    let base = match request.base_revision {
        Some(rev) => rev,
        None => workspace.current_revision().map_err(BranchError::Store)?,
    };
    let branch = workspace
        .create_branch(&name, request.scope.clone(), base)
        .map_err(BranchError::Store)?;
    Ok(CreateOutput {
        branch,
        actor,
        purpose,
    })
}

/// List branches with optional scope and lifecycle filtering under a hard cap.
pub fn list_branches(
    workspace: &mneme_store::Workspace,
    request: &ListRequest,
) -> Result<ListOutput, BranchError> {
    if request.limit == 0 || request.limit > MAX_LIST_LIMIT {
        return Err(BranchError::InvalidInput(format!(
            "limit must be between 1 and {MAX_LIST_LIMIT}"
        )));
    }
    let all = workspace.list_branches().map_err(BranchError::Store)?;
    let filtered: Vec<mneme_store::BranchMetadata> = all
        .into_iter()
        .filter(|branch| {
            let scope_ok = request
                .scope
                .as_ref()
                .is_none_or(|scope| &branch.scope == scope);
            let state_ok = match request.include_closed {
                IncludeClosed::OpenOnly => branch.state == mneme_store::BranchState::Open,
                IncludeClosed::All => true,
            };
            scope_ok && state_ok
        })
        .collect();
    let total_count = slice_count(&filtered);
    let max_items = usize::try_from(request.limit)
        .map_err(|_| BranchError::InvalidInput("limit is out of range".to_owned()))?;
    let truncated = filtered.len() > max_items;
    let branches = filtered.into_iter().take(max_items).collect();
    Ok(ListOutput {
        branches,
        total_count,
        truncated,
    })
}

/// Inspect one branch's metadata, snapshot summary, diff counts, and conflict status.
pub fn inspect_branch(
    workspace: &mneme_store::Workspace,
    request: &InspectRequest,
) -> Result<InspectOutput, BranchError> {
    let branch = resolve_branch_in_scope(
        workspace,
        &request.selector,
        request.expected_scope.as_ref(),
    )?;
    let snapshot = workspace
        .branch_snapshot(branch.branch_id)
        .map_err(BranchError::Store)?;
    let diff = workspace
        .diff_branch(branch.branch_id)
        .map_err(BranchError::Store)?;
    let report = workspace
        .check_branch_conflicts(branch.branch_id)
        .map_err(BranchError::Store)?;
    Ok(InspectOutput {
        branch,
        eligibility_generation: snapshot.eligibility_generation,
        snapshot_record_count: slice_count(&snapshot.records),
        suppressed_branch_record_count: snapshot.suppressed_branch_record_count,
        added_count: slice_count(&diff.added),
        updated_count: slice_count(&diff.updated),
        retracted_count: slice_count(&diff.retracted),
        conflict_count: slice_count(&report.conflicts),
        has_erasure_violations: report.has_erasure_violations(),
        blast_radius_count: slice_count(&report.blast_radius),
    })
}

/// Compute a typed Memory PR diff and live parent conflict report for one branch.
pub fn diff_branch(
    workspace: &mneme_store::Workspace,
    request: &DiffRequest,
) -> Result<DiffOutput, BranchError> {
    if request.max_entries == 0 || request.max_entries > MAX_DIFF_LIMIT {
        return Err(BranchError::InvalidInput(format!(
            "max_entries must be between 1 and {MAX_DIFF_LIMIT}"
        )));
    }
    let branch = resolve_branch_in_scope(
        workspace,
        &request.selector,
        request.expected_scope.as_ref(),
    )?;
    let snapshot = workspace
        .branch_snapshot(branch.branch_id)
        .map_err(BranchError::Store)?;
    let diff = workspace
        .diff_branch(branch.branch_id)
        .map_err(BranchError::Store)?;
    let conflicts = workspace
        .check_branch_conflicts(branch.branch_id)
        .map_err(BranchError::Store)?;
    Ok(DiffOutput {
        branch,
        suppressed_branch_record_count: snapshot.suppressed_branch_record_count,
        diff,
        conflicts,
        max_entries: request.max_entries,
    })
}

/// Rebase an open branch onto the current parent workspace head fail-closed.
pub fn rebase_branch(
    workspace: &mut mneme_store::Workspace,
    request: &RebaseRequest,
) -> Result<RebaseOutput, BranchError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let branch = resolve_branch_in_scope(
        workspace,
        &request.selector,
        request.expected_scope.as_ref(),
    )?;
    let outcome = workspace
        .rebase_branch(branch.branch_id)
        .map_err(BranchError::Store)?;
    Ok(RebaseOutput {
        branch_id: branch.branch_id,
        branch_name: branch.name,
        scope: branch.scope,
        actor,
        outcome,
    })
}

/// Abort and delete an open branch without touching parent blobs or sibling branches.
pub fn abort_branch(
    workspace: &mut mneme_store::Workspace,
    request: &AbortRequest,
) -> Result<AbortOutput, BranchError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let reason = validate_optional_text(request.reason.as_deref(), "reason", MAX_TEXT_BYTES)?;
    let branch = resolve_branch_in_scope(
        workspace,
        &request.selector,
        request.expected_scope.as_ref(),
    )?;
    if branch.state != mneme_store::BranchState::Open {
        return Err(BranchError::Conflict(format!(
            "branch {} is already {}; cannot abort a closed branch",
            branch.name,
            branch.state.as_str()
        )));
    }
    let deleted = workspace
        .delete_branch(branch.branch_id)
        .map_err(BranchError::Store)?;
    if !deleted {
        return Err(BranchError::NotFound(format!(
            "branch {} disappeared before abort",
            branch.branch_id.to_hex()
        )));
    }
    Ok(AbortOutput {
        branch,
        actor,
        reason,
    })
}

/// Serialize [`mneme_store::BranchMetadata`] as structured JSON.
pub fn branch_metadata_json(branch: &mneme_store::BranchMetadata) -> serde_json::Value {
    serde_json::json!({
        "branchId": branch.branch_id.to_hex(),
        "name": branch.name,
        "scope": branch.scope.to_string(),
        "baseRevision": branch.base_revision.to_hex(),
        "baseSequence": branch.base_sequence,
        "baseEligibilityGeneration": branch.base_eligibility_generation,
        "headSequence": branch.head_sequence,
        "state": branch.state.as_str(),
        "createdAtNs": branch.created_at_ns,
        "updatedAtNs": branch.updated_at_ns,
    })
}

/// Serialize one [`CreateOutput`] as structured JSON.
pub fn create_json(output: &CreateOutput) -> serde_json::Value {
    serde_json::json!({
        "branch": branch_metadata_json(&output.branch),
        "actor": output.actor,
        "purpose": output.purpose,
    })
}

/// Serialize one [`ListOutput`] as structured JSON.
pub fn list_json(output: &ListOutput) -> serde_json::Value {
    let branches: Vec<serde_json::Value> =
        output.branches.iter().map(branch_metadata_json).collect();
    serde_json::json!({
        "branches": branches,
        "totalCount": output.total_count,
        "truncated": output.truncated,
    })
}

/// Serialize one [`InspectOutput`] as structured JSON.
pub fn inspect_json(output: &InspectOutput) -> serde_json::Value {
    serde_json::json!({
        "branch": branch_metadata_json(&output.branch),
        "eligibilityGeneration": output.eligibility_generation,
        "snapshotRecordCount": output.snapshot_record_count,
        "suppressedBranchRecordCount": output.suppressed_branch_record_count,
        "diffSummary": {
            "added": output.added_count,
            "updated": output.updated_count,
            "retracted": output.retracted_count,
        },
        "conflictCount": output.conflict_count,
        "hasErasureViolations": output.has_erasure_violations,
        "blastRadiusCount": output.blast_radius_count,
    })
}

/// Serialize one [`DiffOutput`] as bounded structured JSON.
pub fn diff_json(output: &DiffOutput) -> serde_json::Value {
    let cap = u64::from(output.max_entries);
    let added_total = slice_count(&output.diff.added);
    let updated_total = slice_count(&output.diff.updated);
    let retracted_total = slice_count(&output.diff.retracted);
    let added = take_mapped(&output.diff.added, output.max_entries, record_summary_json);
    let updated = take_mapped(
        &output.diff.updated,
        output.max_entries,
        updated_record_json,
    );
    let retracted = take_mapped(
        &output.diff.retracted,
        output.max_entries,
        updated_record_json,
    );
    let diff_truncated = added_total > cap || updated_total > cap || retracted_total > cap;
    let conflict_report = conflict_report_json(&output.conflicts);
    serde_json::json!({
        "branch": branch_metadata_json(&output.branch),
        "eligibilityGeneration": output.diff.eligibility_generation,
        "suppressedBranchRecordCount": output.suppressed_branch_record_count,
        "added": added,
        "updated": updated,
        "retracted": retracted,
        "addedCount": added_total,
        "updatedCount": updated_total,
        "retractedCount": retracted_total,
        "changedCount": output.diff.changed_count(),
        "truncated": diff_truncated,
        "hasConflicts": output.conflicts.has_conflicts(),
        "hasErasureViolations": output.conflicts.has_erasure_violations(),
        "conflicts": conflict_report["conflicts"],
        "conflictsTruncated": conflict_report["conflictsTruncated"],
        "blastRadius": conflict_report["blastRadius"],
        "blastRadiusTruncated": conflict_report["blastRadiusTruncated"],
    })
}

/// Serialize one [`RebaseOutput`] as structured JSON.
pub fn rebase_json(output: &RebaseOutput) -> serde_json::Value {
    match &output.outcome {
        mneme_store::RebaseOutcome::Rebased {
            branch,
            previous_base_revision,
            previous_eligibility_generation,
        } => serde_json::json!({
            "status": "rebased",
            "actor": output.actor,
            "branch": branch_metadata_json(branch),
            "previousBaseRevision": previous_base_revision.to_hex(),
            "previousEligibilityGeneration": previous_eligibility_generation,
        }),
        mneme_store::RebaseOutcome::Conflicted(report) => serde_json::json!({
            "status": "conflicted",
            "actor": output.actor,
            "branchId": output.branch_id.to_hex(),
            "branchName": output.branch_name,
            "scope": output.scope.to_string(),
            "report": conflict_report_json(report),
        }),
    }
}

/// Serialize one [`AbortOutput`] as structured JSON.
pub fn abort_json(output: &AbortOutput) -> serde_json::Value {
    serde_json::json!({
        "aborted": true,
        "branchId": output.branch.branch_id.to_hex(),
        "name": output.branch.name,
        "scope": output.branch.scope.to_string(),
        "actor": output.actor,
        "reason": output.reason,
    })
}

/// Serialize a [`mneme_store::ConflictReport`] with bounded conflicts and blast radius.
pub fn conflict_report_json(report: &mneme_store::ConflictReport) -> serde_json::Value {
    let conflict_count = slice_count(&report.conflicts);
    let blast_count = slice_count(&report.blast_radius);
    let conflicts = take_mapped(&report.conflicts, MAX_CONFLICTS_REPORTED, conflict_json);
    let blast_radius = take_mapped(
        &report.blast_radius,
        MAX_BLAST_RADIUS_REPORTED,
        blast_radius_json,
    );
    serde_json::json!({
        "branchId": report.branch_id.to_hex(),
        "baseRevision": report.base_revision.to_hex(),
        "currentRevision": report.current_revision.to_hex(),
        "baseEligibilityGeneration": report.base_eligibility_generation,
        "currentEligibilityGeneration": report.current_eligibility_generation,
        "hasConflicts": report.has_conflicts(),
        "hasErasureViolations": report.has_erasure_violations(),
        "conflictCount": conflict_count,
        "conflicts": conflicts,
        "conflictsTruncated": conflict_count > u64::from(MAX_CONFLICTS_REPORTED),
        "blastRadiusCount": blast_count,
        "blastRadius": blast_radius,
        "blastRadiusTruncated": blast_count > u64::from(MAX_BLAST_RADIUS_REPORTED),
    })
}

pub(crate) fn slice_count<T>(items: &[T]) -> u64 {
    let mut count = 0_u64;
    for _ in items {
        count = count.saturating_add(1);
    }
    count
}

fn take_mapped<T, U, F>(items: &[T], cap: u32, mut map_fn: F) -> Vec<U>
where
    F: FnMut(&T) -> U,
{
    let mut out = Vec::new();
    let mut emitted = 0_u32;
    for item in items {
        if emitted >= cap {
            break;
        }
        out.push(map_fn(item));
        emitted = emitted.saturating_add(1);
    }
    out
}

/// Serialize one typed [`mneme_store::BranchConflict`] with its deterministic `conflictId`.
pub fn conflict_json(conflict: &mneme_store::BranchConflict) -> serde_json::Value {
    let id = conflict_id(conflict);
    let is_erasure = conflict.is_erasure_violation();
    let blocks_rebase = conflict.blocks_rebase();
    match conflict {
        mneme_store::BranchConflict::StaleBase {
            base_revision,
            base_sequence,
            current_revision,
            current_sequence,
        } => serde_json::json!({
            "conflictId": id,
            "kind": "stale-base",
            "erasureViolation": is_erasure,
            "blocksRebase": blocks_rebase,
            "baseRevision": base_revision.to_hex(),
            "baseSequence": base_sequence,
            "currentRevision": current_revision.to_hex(),
            "currentSequence": current_sequence,
        }),
        mneme_store::BranchConflict::BarrierAdvanced {
            base_generation,
            current_generation,
        } => serde_json::json!({
            "conflictId": id,
            "kind": "barrier-advanced",
            "erasureViolation": is_erasure,
            "blocksRebase": blocks_rebase,
            "baseGeneration": base_generation,
            "currentGeneration": current_generation,
        }),
        mneme_store::BranchConflict::CompetingAssertion {
            subject,
            predicate,
            parent_record_id,
            parent_revision_id,
            branch_record_id,
            branch_revision_id,
            parent_valid_time,
            branch_valid_time,
        } => serde_json::json!({
            "conflictId": id,
            "kind": "competing-assertion",
            "erasureViolation": is_erasure,
            "blocksRebase": blocks_rebase,
            "subject": subject.to_hex(),
            "predicate": predicate,
            "parentRecordId": parent_record_id.to_hex(),
            "parentRevisionId": parent_revision_id.to_hex(),
            "branchRecordId": branch_record_id.to_hex(),
            "branchRevisionId": branch_revision_id.to_hex(),
            "parentValidTime": valid_time_json(*parent_valid_time),
            "branchValidTime": valid_time_json(*branch_valid_time),
            "allowedResolutions": ["keep-parent", "take-branch", "mark-disputed"],
        }),
        mneme_store::BranchConflict::ConcurrentRecordEdit {
            record_id,
            kind,
            base_revision_id,
            parent_revision_id,
            branch_revision_id,
        } => serde_json::json!({
            "conflictId": id,
            "kind": "concurrent-record-edit",
            "erasureViolation": is_erasure,
            "blocksRebase": blocks_rebase,
            "recordId": record_id.to_hex(),
            "recordKind": kind.symbol(),
            "baseRevisionId": base_revision_id.map(mneme_core::RevisionId::to_hex),
            "parentRevisionId": parent_revision_id.to_hex(),
            "branchRevisionId": branch_revision_id.to_hex(),
            "allowedResolutions": ["keep-parent", "take-branch"],
        }),
        mneme_store::BranchConflict::SuppressedRecord {
            record_id,
            revision_id,
            reason,
        } => serde_json::json!({
            "conflictId": id,
            "kind": "suppressed-record",
            "erasureViolation": is_erasure,
            "blocksRebase": blocks_rebase,
            "recordId": record_id.to_hex(),
            "revisionId": revision_id.to_hex(),
            "reason": reason,
            "allowedResolutions": [],
        }),
        mneme_store::BranchConflict::InvalidatedReference {
            branch_record_id,
            branch_revision_id,
            referenced_record_id,
            field,
            reason,
        } => serde_json::json!({
            "conflictId": id,
            "kind": "invalidated-reference",
            "erasureViolation": is_erasure,
            "blocksRebase": blocks_rebase,
            "branchRecordId": branch_record_id.to_hex(),
            "branchRevisionId": branch_revision_id.to_hex(),
            "referencedRecordId": referenced_record_id.to_hex(),
            "field": field,
            "reason": reason,
            "allowedResolutions": [],
        }),
    }
}

fn blast_radius_json(entry: &mneme_store::BlastRadiusEntry) -> serde_json::Value {
    serde_json::json!({
        "dependentRecordId": entry.dependent_record_id.to_hex(),
        "dependentRevisionId": entry.dependent_revision_id.to_hex(),
        "dependentKind": entry.dependent_kind.symbol(),
        "causedBy": entry.caused_by.to_hex(),
        "viaField": entry.via_field,
        "depth": entry.depth,
    })
}

fn record_summary_json(record: &mneme_core::RecordEnvelope) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert(
        "recordId".to_owned(),
        serde_json::json!(record.record_id.to_hex()),
    );
    obj.insert(
        "revisionId".to_owned(),
        serde_json::json!(record.revision_id.to_hex()),
    );
    obj.insert("kind".to_owned(), serde_json::json!(record.kind.symbol()));
    obj.insert(
        "scope".to_owned(),
        serde_json::json!(record.scope.to_string()),
    );
    if let Some(lifecycle) = record.assertion_lifecycle() {
        obj.insert(
            "lifecycle".to_owned(),
            serde_json::json!(lifecycle.symbol()),
        );
    }
    if let Some(predicate) = record
        .payload
        .get("predicate")
        .and_then(mneme_core::Value::as_symbol)
    {
        obj.insert(
            "predicate".to_owned(),
            serde_json::json!(predicate.as_str()),
        );
    }
    if let Some(label) = record
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
    {
        obj.insert("label".to_owned(), serde_json::json!(label));
    }
    if let Some(path_hint) = record
        .payload
        .get("path-hint")
        .and_then(mneme_core::Value::as_string)
    {
        obj.insert("pathHint".to_owned(), serde_json::json!(path_hint));
    }
    serde_json::Value::Object(obj)
}

fn updated_record_json(entry: &mneme_store::UpdatedRecord) -> serde_json::Value {
    serde_json::json!({
        "recordId": entry.record_id.to_hex(),
        "kind": entry.branch.kind.symbol(),
        "baseRevisionId": entry.base.revision_id.to_hex(),
        "branchRevisionId": entry.branch.revision_id.to_hex(),
        "baseLifecycle": entry.base.assertion_lifecycle().map(mneme_core::Lifecycle::symbol),
        "branchLifecycle": entry.branch.assertion_lifecycle().map(mneme_core::Lifecycle::symbol),
        "base": record_summary_json(&entry.base),
        "branch": record_summary_json(&entry.branch),
    })
}

fn valid_time_json(valid_time: mneme_core::ValidTime) -> serde_json::Value {
    match valid_time {
        mneme_core::ValidTime::Unknown => serde_json::json!({ "kind": "unknown" }),
        mneme_core::ValidTime::Bounded { start, end } => serde_json::json!({
            "kind": "bounded",
            "start": start.map(mneme_core::Timestamp::to_rfc3339),
            "end": end.map(mneme_core::Timestamp::to_rfc3339),
        }),
    }
}
