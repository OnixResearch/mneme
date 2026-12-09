//! Versioned procedural playbook operations, live eligibility serialization,
//! and typed MCP tool execution (`mneme_playbook_*`).
//!
//! Shared by the `mneme playbook` CLI subcommands, `mneme agent mcp` (stdio),
//! and the persistent `mnemed` daemon (`Unix` / `HTTP` / `Iroh` MCP).
//! Every operation enforces strict single-scope isolation with uniform
//! `NotFound` masking (zero cross-scope existence oracles), bounded outputs,
//! and preserved revision history across re-verification and retraction.

/// Default maximum number of playbooks returned by listing calls.
pub const DEFAULT_LIST_LIMIT: u32 = 64;
/// Hard ceiling on playbooks returned in one listing call.
pub const MAX_LIST_LIMIT: u32 = 256;
/// Hard ceiling on historical playbook versions emitted in one inspect call.
pub const MAX_HISTORY_VERSIONS: u32 = 128;
/// Maximum UTF-8 byte length for actor labels.
pub const MAX_NAME_BYTES: u32 = 128;
/// Maximum UTF-8 byte length for request IDs and idempotency keys.
pub const MAX_KEY_BYTES: u32 = 256;
/// Maximum UTF-8 byte length for optional reason text.
pub const MAX_TEXT_BYTES: u32 = 1_024;
/// Maximum serialized byte size of one MCP playbook tool response.
pub const MAX_MCP_RESPONSE_BYTES: u64 = 262_144;
/// Default actor label when CLI callers omit `--actor`.
pub const DEFAULT_ACTOR: &str = "local-operator";

const RECORD_ID_BYTES: usize = 16;
const UNAVAILABLE_PLAYBOOK_MESSAGE: &str = "playbook not found in scope";
const UNAVAILABLE_REFERENCE_MESSAGE: &str = "referenced record is missing or unavailable in scope";

/// Whether playbook listing includes non-active playbooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum IncludeInactive {
    /// Return only playbooks whose live eligibility is `Active`.
    ActiveOnly,
    /// Return all playbooks (`Active`, `NeedsReverification`, `Superseded`, `Retracted`).
    All,
}

/// Whether playbook inspection includes retained revision history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum IncludeHistory {
    /// Omit historical revisions.
    No,
    /// Include retained prior and current versions in ascending version order.
    Yes,
}

/// Structured error returned by procedural playbook operations.
#[derive(Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum PlaybookError {
    InvalidInput(String),
    NotFound(String),
    Denied(String),
    Conflict(String),
    Limit(String),
    Store(mneme_store::Failure),
    Memory(mneme_memory::EvidenceError),
}

impl std::fmt::Display for PlaybookError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlaybookError::InvalidInput(msg)
            | PlaybookError::NotFound(msg)
            | PlaybookError::Denied(msg)
            | PlaybookError::Conflict(msg)
            | PlaybookError::Limit(msg) => formatter.write_str(msg),
            PlaybookError::Store(err) => write!(formatter, "{err}"),
            PlaybookError::Memory(err) => write!(formatter, "{err}"),
        }
    }
}

impl PlaybookError {
    /// Convert into an API error preserving error classes cleanly and masking
    /// missing or foreign-scope playbooks uniformly.
    pub fn into_api_error(self) -> mneme_api::ApiError {
        match self {
            PlaybookError::InvalidInput(msg) => mneme_api::ApiError::invalid(msg),
            PlaybookError::NotFound(_) => mneme_api::ApiError::missing(),
            PlaybookError::Denied(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Denied, msg)
            }
            PlaybookError::Conflict(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Conflict, msg)
            }
            PlaybookError::Limit(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, msg)
            }
            PlaybookError::Store(err) => mneme_api::ApiError::from_store(err),
            PlaybookError::Memory(err) => mneme_api::ApiError::from_memory(err),
        }
    }
}

/// Request to create a new procedural playbook (`version = 1`).
#[derive(Clone, Debug)]
pub struct CreateRequest {
    pub scope: mneme_core::ScopeId,
    pub title: String,
    pub actor: String,
    pub trigger_tags: Vec<String>,
    pub preconditions: Vec<String>,
    pub steps: Vec<mneme_memory::PlaybookStep>,
    pub pin_dependencies: Vec<mneme_core::RecordId>,
    pub outcome_evidence: Vec<mneme_core::RecordId>,
    pub idempotency_key: Option<String>,
}

/// Outcome of creating a procedural playbook.
#[derive(Clone, Debug)]
pub struct CreateOutput {
    pub view: mneme_memory::PlaybookView,
    pub workspace_revision: mneme_core::WorkspaceRevisionId,
    pub actor: String,
}

/// Request to list playbooks in one scope.
#[derive(Clone, Debug)]
pub struct ListRequest {
    pub scope: mneme_core::ScopeId,
    pub include_inactive: IncludeInactive,
    pub limit: u32,
}

/// Bounded list of playbooks with live eligibility.
#[derive(Clone, Debug)]
pub struct ListOutput {
    pub scope: mneme_core::ScopeId,
    pub playbooks: Vec<mneme_memory::PlaybookView>,
    pub total_count: u64,
    pub truncated: bool,
    pub workspace_revision: mneme_core::WorkspaceRevisionId,
    pub eligibility_generation: u64,
}

/// Request to inspect one playbook strictly within `scope`.
#[derive(Clone, Debug)]
pub struct InspectRequest {
    pub scope: mneme_core::ScopeId,
    pub playbook_id: mneme_core::RecordId,
    pub include_history: IncludeHistory,
}

/// Inspection result for one playbook with live eligibility and optional history.
#[derive(Clone, Debug)]
pub struct InspectOutput {
    pub view: mneme_memory::PlaybookView,
    pub history: Vec<mneme_memory::ProceduralPlaybook>,
    pub history_total: u64,
    pub history_truncated: bool,
    pub workspace_revision: mneme_core::WorkspaceRevisionId,
    pub eligibility_generation: u64,
}

/// Request to re-verify an existing playbook into its next monotonic version.
#[derive(Clone, Debug)]
pub struct ReverifyRequest {
    pub scope: mneme_core::ScopeId,
    pub playbook_id: mneme_core::RecordId,
    pub actor: String,
    /// `None` re-pins the playbook's existing dependency IDs to their live revisions;
    /// `Some(ids)` replaces the pinned dependency set with `ids` pinned to live revisions.
    pub pin_dependencies: Option<Vec<mneme_core::RecordId>>,
    /// `None` preserves existing outcome evidence IDs; `Some(ids)` replaces them.
    pub outcome_evidence: Option<Vec<mneme_core::RecordId>>,
    pub title: Option<String>,
    pub trigger_tags: Option<Vec<String>>,
    pub preconditions: Option<Vec<String>>,
    pub steps: Option<Vec<mneme_memory::PlaybookStep>>,
    pub idempotency_key: Option<String>,
}

/// Outcome of re-verifying a procedural playbook.
#[derive(Clone, Debug)]
pub struct ReverifyOutput {
    pub view: mneme_memory::PlaybookView,
    pub previous_version: u64,
    pub workspace_revision: mneme_core::WorkspaceRevisionId,
    pub actor: String,
}

/// Request to retract an existing procedural playbook while preserving history.
#[derive(Clone, Debug)]
pub struct RetractRequest {
    pub scope: mneme_core::ScopeId,
    pub playbook_id: mneme_core::RecordId,
    pub actor: String,
    pub reason: Option<String>,
    pub idempotency_key: Option<String>,
}

/// Outcome of retracting a procedural playbook.
#[derive(Clone, Debug)]
pub struct RetractOutput {
    pub view: mneme_memory::PlaybookView,
    pub previous_version: u64,
    pub workspace_revision: mneme_core::WorkspaceRevisionId,
    pub actor: String,
    pub reason: Option<String>,
}

/// Create a new versioned procedural playbook in `request.scope`.
pub fn create_playbook(
    workspace: &mut mneme_store::Workspace,
    request: &CreateRequest,
) -> Result<CreateOutput, PlaybookError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let title = validate_bounded_text(
        &request.title,
        "title",
        mneme_memory::playbook::MAX_PLAYBOOK_TITLE_BYTES,
    )?;
    if request.steps.is_empty() {
        return Err(PlaybookError::InvalidInput(
            "at least one step is required to create a playbook".to_owned(),
        ));
    }
    let trigger_pattern = parse_trigger_tags(&request.trigger_tags)?;
    let idempotency_input =
        validate_optional_key(request.idempotency_key.as_deref(), "idempotency_key")?;

    let snapshot = workspace.snapshot().map_err(PlaybookError::Store)?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(PlaybookError::Store)?;
    let scope_map = same_scope_record_map(&snapshot, &request.scope);

    for entity_id in &trigger_pattern.entities {
        require_live_same_scope_record(&scope_map, &suppressions, *entity_id)?;
    }
    let pinned_dependencies =
        resolve_pinned_dependencies(&scope_map, &suppressions, &request.pin_dependencies)?;
    let outcome_evidence =
        validate_outcome_evidence(&scope_map, &suppressions, &request.outcome_evidence)?;

    let seed = derive_create_seed(
        &request.scope,
        snapshot.revision,
        &title,
        &request.steps,
        &pinned_dependencies,
        idempotency_input.as_deref(),
    );
    let idempotency_key = idempotency_input.unwrap_or_else(|| format!("playbook-create-{seed}"));
    let playbook_id = derive_record_id("mneme.playbook.id.v1", &seed);
    let revision_id = derive_revision_id("mneme.playbook.rev.v1", &seed);

    let draft = mneme_memory::build_playbook(mneme_memory::PlaybookOptions {
        playbook_id,
        revision_id,
        predecessor: None,
        scope: request.scope.clone(),
        version: 1,
        title,
        trigger_pattern,
        preconditions: request.preconditions.clone(),
        steps: request.steps.clone(),
        pinned_dependencies,
        outcome_evidence,
        lifecycle: mneme_memory::PlaybookLifecycle::Active,
        superseded_by: None,
    })
    .map_err(map_memory_error)?;

    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let mut engine = mneme_memory::Engine::new(workspace, access);
    let commit = engine
        .commit(mneme_memory::Batch {
            actor: actor.clone(),
            scope: request.scope.clone(),
            idempotency_key,
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(map_memory_error)?;
    let view = engine
        .playbook(&request.scope, playbook_id)
        .map_err(map_memory_error)?
        .ok_or_else(|| PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned()))?;
    Ok(CreateOutput {
        view,
        workspace_revision: commit.revision,
        actor,
    })
}

/// List procedural playbooks strictly within `request.scope` with live eligibility.
pub fn list_playbooks(
    workspace: &mut mneme_store::Workspace,
    request: &ListRequest,
) -> Result<ListOutput, PlaybookError> {
    if request.limit == 0 || request.limit > MAX_LIST_LIMIT {
        return Err(PlaybookError::InvalidInput(format!(
            "limit must be between 1 and {MAX_LIST_LIMIT}"
        )));
    }
    let workspace_revision = workspace.current_revision().map_err(PlaybookError::Store)?;
    let eligibility_generation = workspace
        .eligibility_generation()
        .map_err(PlaybookError::Store)?;
    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let engine = mneme_memory::Engine::new(workspace, access);
    let mut all = engine.playbooks(&request.scope).map_err(map_memory_error)?;
    all.retain(|view| match request.include_inactive {
        IncludeInactive::ActiveOnly => {
            matches!(view.eligibility, mneme_memory::PlaybookEligibility::Active)
        }
        IncludeInactive::All => true,
    });
    all.sort_by_key(|view| view.playbook.playbook_id);
    let total_count = slice_count(&all);
    let max_items = usize::try_from(request.limit)
        .map_err(|_| PlaybookError::InvalidInput("limit is out of range".to_owned()))?;
    let truncated = all.len() > max_items;
    all.truncate(max_items);
    Ok(ListOutput {
        scope: request.scope.clone(),
        playbooks: all,
        total_count,
        truncated,
        workspace_revision,
        eligibility_generation,
    })
}

/// Inspect one procedural playbook strictly within `request.scope`.
///
/// Missing, foreign-scope, non-playbook, and forgotten IDs all return the exact
/// same [`PlaybookError::NotFound`] error so cross-scope probing is impossible.
pub fn inspect_playbook(
    workspace: &mut mneme_store::Workspace,
    request: &InspectRequest,
) -> Result<InspectOutput, PlaybookError> {
    let workspace_revision = workspace.current_revision().map_err(PlaybookError::Store)?;
    let eligibility_generation = workspace
        .eligibility_generation()
        .map_err(PlaybookError::Store)?;
    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let engine = mneme_memory::Engine::new(workspace, access);
    let view = engine
        .playbook(&request.scope, request.playbook_id)
        .map_err(map_memory_error)?
        .ok_or_else(|| PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned()))?;
    let (history, history_total, history_truncated) = match request.include_history {
        IncludeHistory::No => (Vec::new(), 0, false),
        IncludeHistory::Yes => {
            let mut full = engine
                .playbook_history(&request.scope, request.playbook_id)
                .map_err(map_memory_error)?;
            full.sort_by_key(|entry| entry.version);
            let total = slice_count(&full);
            let cap = usize::try_from(MAX_HISTORY_VERSIONS).map_err(|_| {
                PlaybookError::Limit("history limit exceeds platform range".to_owned())
            })?;
            let truncated = full.len() > cap;
            full.truncate(cap);
            (full, total, truncated)
        }
    };
    Ok(InspectOutput {
        view,
        history,
        history_total,
        history_truncated,
        workspace_revision,
        eligibility_generation,
    })
}

/// Re-verify an existing procedural playbook into its next version with freshly
/// pinned dependencies while preserving prior revisions in history.
pub fn reverify_playbook(
    workspace: &mut mneme_store::Workspace,
    request: &ReverifyRequest,
) -> Result<ReverifyOutput, PlaybookError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let idempotency_input =
        validate_optional_key(request.idempotency_key.as_deref(), "idempotency_key")?;
    let title = request
        .title
        .as_deref()
        .map(|raw| {
            validate_bounded_text(
                raw,
                "title",
                mneme_memory::playbook::MAX_PLAYBOOK_TITLE_BYTES,
            )
        })
        .transpose()?;
    let trigger_pattern = request
        .trigger_tags
        .as_deref()
        .map(parse_trigger_tags)
        .transpose()?;
    if let Some(steps) = &request.steps
        && steps.is_empty()
    {
        return Err(PlaybookError::InvalidInput(
            "steps must contain at least one step when provided".to_owned(),
        ));
    }

    let snapshot = workspace.snapshot().map_err(PlaybookError::Store)?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(PlaybookError::Store)?;
    let scope_map = same_scope_record_map(&snapshot, &request.scope);

    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let prior_view = mneme_memory::Engine::new(workspace, access.clone())
        .playbook(&request.scope, request.playbook_id)
        .map_err(map_memory_error)?
        .ok_or_else(|| PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned()))?;
    let prior = prior_view.playbook;
    if prior.lifecycle == mneme_memory::PlaybookLifecycle::Retracted {
        return Err(PlaybookError::Conflict(
            "cannot reverify a retracted playbook".to_owned(),
        ));
    }

    if let Some(pattern) = &trigger_pattern {
        for entity_id in &pattern.entities {
            require_live_same_scope_record(&scope_map, &suppressions, *entity_id)?;
        }
    }
    let dep_ids: Vec<mneme_core::RecordId> = match &request.pin_dependencies {
        Some(ids) => ids.clone(),
        None => prior
            .pinned_dependencies
            .iter()
            .map(|dep| dep.record_id)
            .collect(),
    };
    let pinned_dependencies = resolve_pinned_dependencies(&scope_map, &suppressions, &dep_ids)?;
    let outcome_ids: Vec<mneme_core::RecordId> = match &request.outcome_evidence {
        Some(ids) => ids.clone(),
        None => prior.outcome_evidence.clone(),
    };
    let outcome_evidence = validate_outcome_evidence(&scope_map, &suppressions, &outcome_ids)?;

    let previous_version = prior.version;
    let seed = derive_transition_seed(
        "reverify",
        &request.scope,
        prior.playbook_id,
        prior.record.revision_id,
        snapshot.revision,
        idempotency_input.as_deref(),
    );
    let idempotency_key = idempotency_input.unwrap_or_else(|| format!("playbook-reverify-{seed}"));
    let revision_id = derive_revision_id("mneme.playbook.reverify.rev.v1", &seed);

    let draft = mneme_memory::build_reverified_playbook(
        &prior,
        mneme_memory::ReverifyPlaybookOptions {
            revision_id,
            pinned_dependencies,
            outcome_evidence,
            title,
            trigger_pattern,
            preconditions: request.preconditions.clone(),
            steps: request.steps.clone(),
        },
    )
    .map_err(map_memory_error)?;

    let mut engine = mneme_memory::Engine::new(workspace, access);
    let commit = engine
        .commit(mneme_memory::Batch {
            actor: actor.clone(),
            scope: request.scope.clone(),
            idempotency_key,
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(map_memory_error)?;
    let view = engine
        .playbook(&request.scope, request.playbook_id)
        .map_err(map_memory_error)?
        .ok_or_else(|| PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned()))?;
    Ok(ReverifyOutput {
        view,
        previous_version,
        workspace_revision: commit.revision,
        actor,
    })
}

/// Retract an existing procedural playbook while preserving prior versions.
pub fn retract_playbook(
    workspace: &mut mneme_store::Workspace,
    request: &RetractRequest,
) -> Result<RetractOutput, PlaybookError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let reason = validate_optional_text(request.reason.as_deref(), "reason", MAX_TEXT_BYTES)?;
    let idempotency_input =
        validate_optional_key(request.idempotency_key.as_deref(), "idempotency_key")?;
    let snapshot = workspace.snapshot().map_err(PlaybookError::Store)?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(PlaybookError::Store)?;
    let scope_map = same_scope_record_map(&snapshot, &request.scope);
    let current_rev = snapshot.revision;

    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let prior_view = mneme_memory::Engine::new(workspace, access.clone())
        .playbook(&request.scope, request.playbook_id)
        .map_err(map_memory_error)?
        .ok_or_else(|| PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned()))?;
    let prior = prior_view.playbook;
    if prior.lifecycle == mneme_memory::PlaybookLifecycle::Retracted {
        return Err(PlaybookError::Conflict(
            "playbook is already retracted".to_owned(),
        ));
    }

    let previous_version = prior.version;
    let seed = derive_transition_seed(
        "retract",
        &request.scope,
        prior.playbook_id,
        prior.record.revision_id,
        current_rev,
        idempotency_input.as_deref(),
    );
    let idempotency_key = idempotency_input.unwrap_or_else(|| format!("playbook-retract-{seed}"));
    let revision_id = derive_revision_id("mneme.playbook.retract.rev.v1", &seed);

    let live_ref = |id: mneme_core::RecordId| {
        require_live_same_scope_record(&scope_map, &suppressions, id).is_ok()
    };
    let all_refs_live = prior.trigger_pattern.entities.iter().copied().all(live_ref)
        && prior
            .pinned_dependencies
            .iter()
            .all(|dep| live_ref(dep.record_id))
        && prior.outcome_evidence.iter().copied().all(live_ref);
    let draft = if all_refs_live {
        mneme_memory::build_retracted_playbook(&prior, revision_id).map_err(map_memory_error)?
    } else {
        let next_version = prior
            .version
            .checked_add(1)
            .ok_or_else(|| PlaybookError::InvalidInput("playbook version overflow".to_owned()))?;
        let mut trigger_pattern = prior.trigger_pattern.clone();
        trigger_pattern.entities.retain(|id| live_ref(*id));
        let pinned_dependencies = prior
            .pinned_dependencies
            .iter()
            .filter(|dep| live_ref(dep.record_id))
            .cloned()
            .collect();
        let outcome_evidence = prior
            .outcome_evidence
            .iter()
            .copied()
            .filter(|id| live_ref(*id))
            .collect();
        mneme_memory::build_playbook(mneme_memory::PlaybookOptions {
            playbook_id: prior.playbook_id,
            revision_id,
            predecessor: Some(prior.record.revision_id),
            scope: prior.record.scope.clone(),
            version: next_version,
            title: prior.title.clone(),
            trigger_pattern,
            preconditions: prior.preconditions.clone(),
            steps: prior.steps.clone(),
            pinned_dependencies,
            outcome_evidence,
            lifecycle: mneme_memory::PlaybookLifecycle::Retracted,
            superseded_by: None,
        })
        .map_err(map_memory_error)?
    };

    let mut engine = mneme_memory::Engine::new(workspace, access);
    let commit = engine
        .commit(mneme_memory::Batch {
            actor: actor.clone(),
            scope: request.scope.clone(),
            idempotency_key,
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(map_memory_error)?;
    let view = engine
        .playbook(&request.scope, request.playbook_id)
        .map_err(map_memory_error)?
        .ok_or_else(|| PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned()))?;
    Ok(RetractOutput {
        view,
        previous_version,
        workspace_revision: commit.revision,
        actor,
        reason,
    })
}

/// Serialize one [`mneme_memory::InvalidationReason`] without leaking erased content.
pub fn invalidation_reason_json(reason: &mneme_memory::InvalidationReason) -> serde_json::Value {
    match reason {
        mneme_memory::InvalidationReason::DependencyRevisionChanged {
            record_id,
            expected_revision,
            actual_revision,
            expected_digest,
            actual_digest,
        } => serde_json::json!({
            "kind": "dependency-revision-changed",
            "recordId": record_id.to_hex(),
            "expectedRevision": expected_revision.map(mneme_core::RevisionId::to_hex),
            "actualRevision": actual_revision.to_hex(),
            "expectedDigest": expected_digest.map(|digest| digest.to_string()),
            "actualDigest": actual_digest.map(|digest| digest.to_string()),
        }),
        mneme_memory::InvalidationReason::DependencyRetracted { record_id } => serde_json::json!({
            "kind": "dependency-retracted",
            "recordId": record_id.to_hex(),
        }),
        mneme_memory::InvalidationReason::DependencyErased { record_id } => serde_json::json!({
            "kind": "dependency-erased",
            "recordId": record_id.to_hex(),
        }),
        mneme_memory::InvalidationReason::OutcomeEvidenceLost { record_id } => serde_json::json!({
            "kind": "outcome-evidence-lost",
            "recordId": record_id.to_hex(),
        }),
    }
}

/// Serialize live [`mneme_memory::PlaybookEligibility`] as structured JSON.
pub fn eligibility_json(eligibility: &mneme_memory::PlaybookEligibility) -> serde_json::Value {
    match eligibility {
        mneme_memory::PlaybookEligibility::Active => serde_json::json!({
            "status": "active",
            "reasons": [],
        }),
        mneme_memory::PlaybookEligibility::NeedsReverification { reasons } => {
            let items: Vec<serde_json::Value> =
                reasons.iter().map(invalidation_reason_json).collect();
            serde_json::json!({
                "status": "needs-reverification",
                "reasons": items,
            })
        }
        mneme_memory::PlaybookEligibility::Superseded => serde_json::json!({
            "status": "superseded",
            "reasons": [],
        }),
        mneme_memory::PlaybookEligibility::Retracted => serde_json::json!({
            "status": "retracted",
            "reasons": [],
        }),
    }
}

/// Serialize one [`mneme_memory::ProceduralPlaybook`] record version.
pub fn playbook_record_json(playbook: &mneme_memory::ProceduralPlaybook) -> serde_json::Value {
    let trigger_entities: Vec<String> = playbook
        .trigger_pattern
        .entities
        .iter()
        .map(|id| id.to_hex())
        .collect();
    let steps: Vec<serde_json::Value> = playbook
        .steps
        .iter()
        .map(|step| {
            serde_json::json!({
                "instruction": step.instruction,
                "verification": step.verification,
            })
        })
        .collect();
    let dependencies: Vec<serde_json::Value> = playbook
        .pinned_dependencies
        .iter()
        .map(|dep| {
            serde_json::json!({
                "recordId": dep.record_id.to_hex(),
                "expectedRevision": dep.expected_revision.map(mneme_core::RevisionId::to_hex),
                "expectedDigest": dep.expected_digest.map(|digest| digest.to_string()),
            })
        })
        .collect();
    let outcomes: Vec<String> = playbook
        .outcome_evidence
        .iter()
        .map(|id| id.to_hex())
        .collect();
    serde_json::json!({
        "playbookId": playbook.playbook_id.to_hex(),
        "revisionId": playbook.record.revision_id.to_hex(),
        "predecessor": playbook.record.predecessor.map(mneme_core::RevisionId::to_hex),
        "scope": playbook.record.scope.to_string(),
        "version": playbook.version,
        "title": playbook.title,
        "lifecycle": playbook.lifecycle.symbol(),
        "supersededBy": playbook.superseded_by.map(mneme_core::RecordId::to_hex),
        "triggerPattern": {
            "entities": trigger_entities,
            "fileTags": playbook.trigger_pattern.file_tags,
            "predicates": playbook.trigger_pattern.predicates,
        },
        "preconditions": playbook.preconditions,
        "steps": steps,
        "pinnedDependencies": dependencies,
        "outcomeEvidence": outcomes,
    })
}

/// Serialize one [`mneme_memory::PlaybookView`] pairing record + live eligibility.
pub fn playbook_view_json(view: &mneme_memory::PlaybookView) -> serde_json::Value {
    let mut record = playbook_record_json(&view.playbook);
    if let Some(map) = record.as_object_mut() {
        map.insert(
            "eligibility".to_owned(),
            eligibility_json(&view.eligibility),
        );
    }
    record
}

/// Serialize one [`CreateOutput`] as structured JSON.
pub fn create_json(output: &CreateOutput) -> serde_json::Value {
    serde_json::json!({
        "playbook": playbook_view_json(&output.view),
        "workspaceRevision": output.workspace_revision.to_hex(),
        "actor": output.actor,
    })
}

/// Serialize one [`ListOutput`] as structured JSON.
pub fn list_json(output: &ListOutput) -> serde_json::Value {
    let playbooks: Vec<serde_json::Value> =
        output.playbooks.iter().map(playbook_view_json).collect();
    serde_json::json!({
        "scope": output.scope.to_string(),
        "playbooks": playbooks,
        "totalCount": output.total_count,
        "truncated": output.truncated,
        "workspaceRevision": output.workspace_revision.to_hex(),
        "eligibilityGeneration": output.eligibility_generation,
    })
}

/// Serialize one [`InspectOutput`] as structured JSON.
pub fn inspect_json(output: &InspectOutput) -> serde_json::Value {
    let history: Vec<serde_json::Value> = output.history.iter().map(playbook_record_json).collect();
    serde_json::json!({
        "playbook": playbook_view_json(&output.view),
        "history": history,
        "historyCount": output.history_total,
        "historyTruncated": output.history_truncated,
        "workspaceRevision": output.workspace_revision.to_hex(),
        "eligibilityGeneration": output.eligibility_generation,
    })
}

/// Serialize one [`ReverifyOutput`] as structured JSON.
pub fn reverify_json(output: &ReverifyOutput) -> serde_json::Value {
    serde_json::json!({
        "playbook": playbook_view_json(&output.view),
        "previousVersion": output.previous_version,
        "workspaceRevision": output.workspace_revision.to_hex(),
        "actor": output.actor,
    })
}

/// Serialize one [`RetractOutput`] as structured JSON.
pub fn retract_json(output: &RetractOutput) -> serde_json::Value {
    serde_json::json!({
        "playbook": playbook_view_json(&output.view),
        "previousVersion": output.previous_version,
        "workspaceRevision": output.workspace_revision.to_hex(),
        "actor": output.actor,
        "reason": output.reason,
    })
}

fn same_scope_record_map<'a>(
    snapshot: &'a mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope> {
    snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope)
        .map(|record| (record.record_id, record))
        .collect()
}

fn require_live_same_scope_record<'a>(
    scope_map: &std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
    suppressions: &[mneme_store::RetentionSuppression],
    record_id: mneme_core::RecordId,
) -> Result<&'a mneme_core::RecordEnvelope, PlaybookError> {
    let Some(record) = scope_map.get(&record_id).copied() else {
        return Err(PlaybookError::NotFound(
            UNAVAILABLE_REFERENCE_MESSAGE.to_owned(),
        ));
    };
    if is_suppressed(suppressions, record.record_id, record.revision_id)
        || is_source_unavailable(record)
    {
        return Err(PlaybookError::NotFound(
            UNAVAILABLE_REFERENCE_MESSAGE.to_owned(),
        ));
    }
    Ok(record)
}

fn resolve_pinned_dependencies(
    scope_map: &std::collections::BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
    suppressions: &[mneme_store::RetentionSuppression],
    ids: &[mneme_core::RecordId],
) -> Result<Vec<mneme_memory::PinnedDependency>, PlaybookError> {
    let max_deps = usize::try_from(mneme_memory::playbook::MAX_PLAYBOOK_DEPENDENCIES)
        .map_err(|_| PlaybookError::Limit("dependency limit out of range".to_owned()))?;
    if ids.len() > max_deps {
        return Err(PlaybookError::Limit(format!(
            "pinned_dependencies exceeds bound of {}",
            mneme_memory::playbook::MAX_PLAYBOOK_DEPENDENCIES
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut pinned = Vec::with_capacity(ids.len());
    for record_id in ids {
        if !seen.insert(*record_id) {
            continue;
        }
        let record = require_live_same_scope_record(scope_map, suppressions, *record_id)?;
        pinned.push(mneme_memory::PinnedDependency {
            record_id: *record_id,
            expected_revision: Some(record.revision_id),
            expected_digest: Some(record.payload_digest_with(mneme_core::HashAlgorithm::Blake3)),
        });
    }
    Ok(pinned)
}

fn validate_outcome_evidence(
    scope_map: &std::collections::BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
    suppressions: &[mneme_store::RetentionSuppression],
    ids: &[mneme_core::RecordId],
) -> Result<Vec<mneme_core::RecordId>, PlaybookError> {
    let max_outcomes = usize::try_from(mneme_memory::playbook::MAX_PLAYBOOK_OUTCOMES)
        .map_err(|_| PlaybookError::Limit("outcome evidence limit out of range".to_owned()))?;
    if ids.len() > max_outcomes {
        return Err(PlaybookError::Limit(format!(
            "outcome_evidence exceeds bound of {}",
            mneme_memory::playbook::MAX_PLAYBOOK_OUTCOMES
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut validated = Vec::with_capacity(ids.len());
    for record_id in ids {
        if !seen.insert(*record_id) {
            continue;
        }
        let _record = require_live_same_scope_record(scope_map, suppressions, *record_id)?;
        validated.push(*record_id);
    }
    Ok(validated)
}

fn is_suppressed(
    suppressions: &[mneme_store::RetentionSuppression],
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.target == record_id
            && matches!(
                suppression.mode,
                mneme_store::SuppressionMode::Forgotten | mneme_store::SuppressionMode::Withdrawn
            )
            && suppression.revision.is_none_or(|rev| rev == revision_id)
    })
}

fn is_source_unavailable(record: &mneme_core::RecordEnvelope) -> bool {
    if record.kind != mneme_core::RecordKind::SourceRevision {
        return false;
    }
    mneme_memory::SourceView::parse(record.clone())
        .ok()
        .is_some_and(|source| {
            matches!(
                source.availability,
                mneme_memory::SourceAvailability::Erased | mneme_memory::SourceAvailability::Pruned
            )
        })
}

fn parse_trigger_tags(tags: &[String]) -> Result<mneme_memory::TriggerPattern, PlaybookError> {
    let mut pattern = mneme_memory::TriggerPattern::default();
    for raw in tags {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PlaybookError::InvalidInput(
                "trigger tag must not be empty".to_owned(),
            ));
        }
        if let Some(hex) = trimmed.strip_prefix("entity:") {
            let id = mneme_core::RecordId::from_hex(hex.trim()).map_err(|msg| {
                PlaybookError::InvalidInput(format!("invalid trigger entity: {msg}"))
            })?;
            pattern.entities.push(id);
        } else if let Some(pred) = trimmed.strip_prefix("predicate:") {
            let clean = validate_bounded_text(
                pred,
                "trigger predicate",
                mneme_memory::playbook::MAX_TAG_BYTES,
            )?;
            pattern.predicates.push(clean);
        } else {
            let file_tag = trimmed.strip_prefix("file:").unwrap_or(trimmed);
            let clean = validate_bounded_text(
                file_tag,
                "trigger tag",
                mneme_memory::playbook::MAX_TAG_BYTES,
            )?;
            pattern.file_tags.push(clean);
        }
    }
    Ok(pattern)
}

fn validate_bounded_label(
    value: &str,
    field: &str,
    max_bytes: u32,
) -> Result<String, PlaybookError> {
    let trimmed = value.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| PlaybookError::InvalidInput(format!("{field} max length out of range")))?;
    if trimmed.is_empty()
        || trimmed != value
        || trimmed.len() > max_len
        || trimmed.chars().any(char::is_control)
    {
        return Err(PlaybookError::InvalidInput(format!(
            "{field} must be non-empty, trimmed, at most {max_bytes} bytes, and contain no control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

fn validate_bounded_text(
    value: &str,
    field: &str,
    max_bytes: u32,
) -> Result<String, PlaybookError> {
    let trimmed = value.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| PlaybookError::InvalidInput(format!("{field} max length out of range")))?;
    if trimmed.is_empty()
        || trimmed.len() > max_len
        || trimmed
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(PlaybookError::InvalidInput(format!(
            "{field} must be non-empty, at most {max_bytes} bytes, and contain no control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_text(
    value: Option<&str>,
    field: &str,
    max_bytes: u32,
) -> Result<Option<String>, PlaybookError> {
    value
        .map(|raw| validate_bounded_text(raw, field, max_bytes))
        .transpose()
}

fn validate_optional_key(
    value: Option<&str>,
    field: &str,
) -> Result<Option<String>, PlaybookError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    let max_len = usize::try_from(MAX_KEY_BYTES)
        .map_err(|_| PlaybookError::InvalidInput(format!("{field} max length out of range")))?;
    if trimmed.is_empty()
        || trimmed != raw
        || trimmed.len() > max_len
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(PlaybookError::InvalidInput(format!(
            "{field} must be non-empty, trimmed, at most {MAX_KEY_BYTES} bytes, and contain no whitespace or control characters"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

fn derive_create_seed(
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    title: &str,
    steps: &[mneme_memory::PlaybookStep],
    deps: &[mneme_memory::PinnedDependency],
    idempotency_key: Option<&str>,
) -> String {
    let mut material = Vec::new();
    material.extend_from_slice(b"mneme.playbook.create.v1\0");
    material.extend_from_slice(scope.to_string().as_bytes());
    material.push(0);
    if let Some(key) = idempotency_key {
        material.extend_from_slice(b"key:");
        material.extend_from_slice(key.as_bytes());
    } else {
        material.extend_from_slice(base_revision.as_bytes());
        material.push(0);
        material.extend_from_slice(title.as_bytes());
        for step in steps {
            material.push(0);
            material.extend_from_slice(step.instruction.as_bytes());
        }
        for dep in deps {
            material.push(0);
            material.extend_from_slice(dep.record_id.as_bytes());
        }
    }
    mneme_core::ContentDigest::of_source_bytes(&material).to_hex()
}

fn derive_transition_seed(
    action: &str,
    scope: &mneme_core::ScopeId,
    playbook_id: mneme_core::RecordId,
    prior_rev: mneme_core::RevisionId,
    workspace_rev: mneme_core::WorkspaceRevisionId,
    idempotency_key: Option<&str>,
) -> String {
    let mut material = Vec::new();
    material.extend_from_slice(b"mneme.playbook.transition.v1\0");
    material.extend_from_slice(action.as_bytes());
    material.push(0);
    material.extend_from_slice(scope.to_string().as_bytes());
    material.push(0);
    material.extend_from_slice(playbook_id.as_bytes());
    material.push(0);
    material.extend_from_slice(prior_rev.as_bytes());
    material.push(0);
    if let Some(key) = idempotency_key {
        material.extend_from_slice(b"key:");
        material.extend_from_slice(key.as_bytes());
    } else {
        material.extend_from_slice(workspace_rev.as_bytes());
    }
    mneme_core::ContentDigest::of_source_bytes(&material).to_hex()
}

fn derive_record_id(domain: &str, seed: &str) -> mneme_core::RecordId {
    let mut input = Vec::with_capacity(domain.len().saturating_add(seed.len()).saturating_add(1));
    input.extend_from_slice(domain.as_bytes());
    input.push(0);
    input.extend_from_slice(seed.as_bytes());
    let digest = mneme_core::ContentDigest::of_source_bytes(&input);
    let mut bytes = [0_u8; RECORD_ID_BYTES];
    bytes.copy_from_slice(&digest.as_bytes()[..RECORD_ID_BYTES]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn derive_revision_id(domain: &str, seed: &str) -> mneme_core::RevisionId {
    let mut input = Vec::with_capacity(domain.len().saturating_add(seed.len()).saturating_add(1));
    input.extend_from_slice(domain.as_bytes());
    input.push(0);
    input.extend_from_slice(seed.as_bytes());
    let digest = mneme_core::ContentDigest::of_source_bytes(&input);
    let mut bytes = [0_u8; RECORD_ID_BYTES];
    bytes.copy_from_slice(&digest.as_bytes()[..RECORD_ID_BYTES]);
    mneme_core::RevisionId::from_bytes(bytes)
}

fn map_memory_error(error: mneme_memory::EvidenceError) -> PlaybookError {
    match error {
        mneme_memory::EvidenceError::Missing { .. } => {
            PlaybookError::NotFound(UNAVAILABLE_PLAYBOOK_MESSAGE.to_owned())
        }
        mneme_memory::EvidenceError::Policy(message)
            if message.contains("missing or unavailable in the playbook scope") =>
        {
            PlaybookError::NotFound(UNAVAILABLE_REFERENCE_MESSAGE.to_owned())
        }
        other => PlaybookError::Memory(other),
    }
}

fn slice_count<T>(items: &[T]) -> u64 {
    let mut count = 0_u64;
    for _ in items {
        count = count.saturating_add(1);
    }
    count
}

/// Typed MCP tool schemas, strict argument parsing, and scope-isolated
/// execution for procedural playbooks (`mneme_playbook_*`).
///
/// Shared by both `mneme agent mcp` (stdio) and `mnemed` (Unix/HTTP/Iroh MCP).
pub mod mcp {
    use super::{
        CreateRequest, DEFAULT_LIST_LIMIT, IncludeHistory, IncludeInactive, InspectRequest,
        ListRequest, MAX_KEY_BYTES, MAX_LIST_LIMIT, MAX_MCP_RESPONSE_BYTES, MAX_NAME_BYTES,
        PlaybookError, ReverifyRequest, create_json, create_playbook, inspect_json,
        inspect_playbook, list_json, list_playbooks, reverify_json, reverify_playbook,
    };
    use crate::branches::mcp::{ScopeBinding, ScopeRequirement};

    const CONTRACT_VERSION: u64 = 1;

    pub const TOOL_CREATE: &str = "mneme_playbook_create";
    pub const TOOL_LIST: &str = "mneme_playbook_list";
    pub const TOOL_INSPECT: &str = "mneme_playbook_inspect";
    pub const TOOL_REVERIFY: &str = "mneme_playbook_reverify";

    /// Whether `name` is one of the four procedural playbook MCP tools.
    pub fn is_tool(name: &str) -> bool {
        matches!(name, TOOL_CREATE | TOOL_LIST | TOOL_INSPECT | TOOL_REVERIFY)
    }

    /// Whether `name` mutates workspace state (requires write / `SyncPush` authority).
    pub fn is_write_tool(name: &str) -> bool {
        matches!(name, TOOL_CREATE | TOOL_REVERIFY)
    }

    /// Parsed, validated playbook MCP operation ready for authorized execution.
    #[derive(Clone, Debug)]
    pub struct ParsedPlaybookCall {
        pub request_id: String,
        pub scope: mneme_core::ScopeId,
        pub op: PlaybookOp,
    }

    impl ParsedPlaybookCall {
        /// Whether this call mutates workspace state.
        pub const fn is_write(&self) -> bool {
            matches!(self.op, PlaybookOp::Create(_) | PlaybookOp::Reverify(_))
        }
    }

    /// Typed operation payload for one playbook MCP call.
    #[derive(Clone, Debug)]
    #[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
    pub enum PlaybookOp {
        Create(CreateArgs),
        List(ListArgs),
        Inspect(InspectArgs),
        Reverify(ReverifyArgs),
    }

    #[derive(Clone, Debug)]
    pub struct CreateArgs {
        pub title: String,
        pub actor: Option<String>,
        pub trigger_tags: Vec<String>,
        pub preconditions: Vec<String>,
        pub steps: Vec<mneme_memory::PlaybookStep>,
        pub pin_dependencies: Vec<mneme_core::RecordId>,
        pub outcome_evidence: Vec<mneme_core::RecordId>,
        pub idempotency_key: Option<String>,
    }

    #[derive(Clone, Debug)]
    pub struct ListArgs {
        pub include_inactive: IncludeInactive,
        pub limit: u32,
    }

    #[derive(Clone, Debug)]
    pub struct InspectArgs {
        pub playbook_id: mneme_core::RecordId,
        pub include_history: IncludeHistory,
    }

    #[derive(Clone, Debug)]
    pub struct ReverifyArgs {
        pub playbook_id: mneme_core::RecordId,
        pub actor: Option<String>,
        pub pin_dependencies: Option<Vec<mneme_core::RecordId>>,
        pub outcome_evidence: Option<Vec<mneme_core::RecordId>>,
        pub title: Option<String>,
        pub trigger_tags: Option<Vec<String>>,
        pub preconditions: Option<Vec<String>>,
        pub steps: Option<Vec<mneme_memory::PlaybookStep>>,
        pub idempotency_key: Option<String>,
    }

    /// Encoded response from one playbook MCP call.
    #[derive(Clone, Debug)]
    pub struct PlaybookReply {
        pub text: String,
        pub ok: bool,
    }

    const CREATE_FIELDS: &[&str] = &[
        "contract_version",
        "request_id",
        "scope",
        "title",
        "actor",
        "trigger_tags",
        "preconditions",
        "steps",
        "pin_dependencies",
        "outcome_evidence",
        "idempotency_key",
    ];
    const LIST_FIELDS: &[&str] = &[
        "contract_version",
        "request_id",
        "scope",
        "include_inactive",
        "limit",
    ];
    const INSPECT_FIELDS: &[&str] = &[
        "contract_version",
        "request_id",
        "scope",
        "playbook_id",
        "history",
    ];
    const REVERIFY_FIELDS: &[&str] = &[
        "contract_version",
        "request_id",
        "scope",
        "playbook_id",
        "actor",
        "pin_dependencies",
        "outcome_evidence",
        "title",
        "trigger_tags",
        "preconditions",
        "steps",
        "idempotency_key",
    ];

    /// Validate and parse one playbook MCP tool call before opening storage.
    pub fn parse_call(
        name: &str,
        arguments: Option<&serde_json::Value>,
        binding: ScopeBinding<'_>,
    ) -> Result<ParsedPlaybookCall, mneme_api::ApiError> {
        let object = arguments
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid(format!("{name} arguments must be an object"))
            })?;
        let allowed = allowed_fields(name)?;
        for key in object.keys() {
            if !allowed.contains(&key.as_str()) {
                return Err(mneme_api::ApiError::invalid(format!(
                    "unsupported argument {key:?} for {name}"
                )));
            }
        }
        check_contract_version(object)?;
        let request_id = required_bounded_str(object, "request_id", MAX_KEY_BYTES)?.to_owned();
        let scope = resolve_scope(object, binding)?;
        let op = match name {
            TOOL_CREATE => PlaybookOp::Create(parse_create(object)?),
            TOOL_LIST => PlaybookOp::List(parse_list(object)?),
            TOOL_INSPECT => PlaybookOp::Inspect(parse_inspect(object)?),
            TOOL_REVERIFY => PlaybookOp::Reverify(parse_reverify(object)?),
            _ => {
                return Err(mneme_api::ApiError::invalid(format!(
                    "unknown playbook MCP tool {name:?}"
                )));
            }
        };
        Ok(ParsedPlaybookCall {
            request_id,
            scope,
            op,
        })
    }

    /// Execute one read-only playbook MCP call (`list` or `inspect`) strictly within `call.scope`.
    pub fn execute_read(
        workspace: &mut mneme_store::Workspace,
        call: &ParsedPlaybookCall,
    ) -> Result<PlaybookReply, mneme_api::ApiError> {
        let mut body = match &call.op {
            PlaybookOp::List(args) => {
                let listed = list_playbooks(
                    workspace,
                    &ListRequest {
                        scope: call.scope.clone(),
                        include_inactive: args.include_inactive,
                        limit: args.limit,
                    },
                )
                .map_err(PlaybookError::into_api_error)?;
                list_json(&listed)
            }
            PlaybookOp::Inspect(args) => {
                let inspected = inspect_playbook(
                    workspace,
                    &InspectRequest {
                        scope: call.scope.clone(),
                        playbook_id: args.playbook_id,
                        include_history: args.include_history,
                    },
                )
                .map_err(PlaybookError::into_api_error)?;
                inspect_json(&inspected)
            }
            PlaybookOp::Create(_) | PlaybookOp::Reverify(_) => {
                return Err(mneme_api::ApiError::invalid(
                    "write playbook operation cannot execute on read path",
                ));
            }
        };
        if let Some(map) = body.as_object_mut() {
            map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
        }
        encode_bounded(&body)
    }

    /// Execute one mutating playbook MCP call (`create` or `reverify`) strictly within `call.scope`.
    pub fn execute_write(
        workspace: &mut mneme_store::Workspace,
        principal: &str,
        call: &ParsedPlaybookCall,
    ) -> Result<PlaybookReply, mneme_api::ApiError> {
        let mut body = match &call.op {
            PlaybookOp::Create(args) => {
                let actor = bound_actor(principal, args.actor.as_deref())?;
                let created = create_playbook(
                    workspace,
                    &CreateRequest {
                        scope: call.scope.clone(),
                        title: args.title.clone(),
                        actor,
                        trigger_tags: args.trigger_tags.clone(),
                        preconditions: args.preconditions.clone(),
                        steps: args.steps.clone(),
                        pin_dependencies: args.pin_dependencies.clone(),
                        outcome_evidence: args.outcome_evidence.clone(),
                        idempotency_key: args.idempotency_key.clone(),
                    },
                )
                .map_err(PlaybookError::into_api_error)?;
                create_json(&created)
            }
            PlaybookOp::Reverify(args) => {
                let actor = bound_actor(principal, args.actor.as_deref())?;
                let reverified = reverify_playbook(
                    workspace,
                    &ReverifyRequest {
                        scope: call.scope.clone(),
                        playbook_id: args.playbook_id,
                        actor,
                        pin_dependencies: args.pin_dependencies.clone(),
                        outcome_evidence: args.outcome_evidence.clone(),
                        title: args.title.clone(),
                        trigger_tags: args.trigger_tags.clone(),
                        preconditions: args.preconditions.clone(),
                        steps: args.steps.clone(),
                        idempotency_key: args.idempotency_key.clone(),
                    },
                )
                .map_err(PlaybookError::into_api_error)?;
                reverify_json(&reverified)
            }
            PlaybookOp::List(_) | PlaybookOp::Inspect(_) => {
                return Err(mneme_api::ApiError::invalid(
                    "read playbook operation cannot execute on write path",
                ));
            }
        };
        if let Some(map) = body.as_object_mut() {
            map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
        }
        encode_bounded(&body)
    }

    /// JSON Schemas for all four procedural playbook MCP tools advertised by `tools/list`.
    pub fn tools(scope_required: ScopeRequirement) -> Vec<serde_json::Value> {
        vec![
            create_tool(scope_required),
            list_tool(scope_required),
            inspect_tool(scope_required),
            reverify_tool(scope_required),
        ]
    }

    fn bound_actor(principal: &str, explicit: Option<&str>) -> Result<String, mneme_api::ApiError> {
        if let Some(actor) = explicit
            && actor != principal
        {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Denied,
                "actor must match the authenticated session principal",
            ));
        }
        Ok(principal.to_owned())
    }

    fn encode_bounded(payload: &serde_json::Value) -> Result<PlaybookReply, mneme_api::ApiError> {
        let text = serde_json::to_string(payload).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Failed,
                "cannot encode playbook response",
            )
        })?;
        let bytes = u64::try_from(text.len()).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                "playbook response length is out of range",
            )
        })?;
        if bytes > MAX_MCP_RESPONSE_BYTES {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!(
                    "playbook response exceeds maximum bounded size of {MAX_MCP_RESPONSE_BYTES} bytes"
                ),
            ));
        }
        Ok(PlaybookReply { text, ok: true })
    }

    fn allowed_fields(name: &str) -> Result<&'static [&'static str], mneme_api::ApiError> {
        match name {
            TOOL_CREATE => Ok(CREATE_FIELDS),
            TOOL_LIST => Ok(LIST_FIELDS),
            TOOL_INSPECT => Ok(INSPECT_FIELDS),
            TOOL_REVERIFY => Ok(REVERIFY_FIELDS),
            _ => Err(mneme_api::ApiError::invalid(format!(
                "unknown playbook MCP tool {name:?}"
            ))),
        }
    }

    fn check_contract_version(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), mneme_api::ApiError> {
        let version = object
            .get("contract_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid("contract_version must be a non-negative integer")
            })?;
        if version != CONTRACT_VERSION {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::UnsupportedVersion,
                format!(
                    "unsupported contract_version {version}; supported version is {CONTRACT_VERSION}"
                ),
            ));
        }
        Ok(())
    }

    fn resolve_scope(
        object: &serde_json::Map<String, serde_json::Value>,
        binding: ScopeBinding<'_>,
    ) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
        if let Some(raw) = object.get("scope") {
            let text = raw
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid("scope must be a string"))?;
            return parse_scope_label(text);
        }
        match binding {
            ScopeBinding::ExplicitRequired => {
                Err(mneme_api::ApiError::invalid("scope is required"))
            }
            ScopeBinding::Bound(scopes) => {
                let mut iter = scopes.iter();
                match (iter.next(), iter.next()) {
                    (Some(only), None) => Ok(only.clone()),
                    _ => Err(mneme_api::ApiError::invalid(
                        "scope is required when the session binds multiple scopes",
                    )),
                }
            }
        }
    }

    fn parse_scope_label(text: &str) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
        let (class, local) = text
            .split_once(':')
            .ok_or_else(|| mneme_api::ApiError::invalid("scope must be class:local"))?;
        let class = mneme_core::ScopeClass::parse(class)
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown scope class {class}")))?;
        mneme_core::ScopeId::new(class, local).map_err(mneme_api::ApiError::invalid)
    }

    fn parse_create(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<CreateArgs, mneme_api::ApiError> {
        let title = required_bounded_str(
            object,
            "title",
            mneme_memory::playbook::MAX_PLAYBOOK_TITLE_BYTES,
        )?
        .to_owned();
        let actor = optional_bounded_str(object, "actor", MAX_NAME_BYTES)?.map(ToOwned::to_owned);
        let trigger_tags = optional_string_array(
            object,
            "trigger_tags",
            mneme_memory::playbook::MAX_TRIGGER_FILE_TAGS,
            mneme_memory::playbook::MAX_TAG_BYTES,
        )?
        .unwrap_or_default();
        let preconditions = optional_string_array(
            object,
            "preconditions",
            mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITIONS,
            mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITION_BYTES,
        )?
        .unwrap_or_default();
        let steps = parse_steps_array(
            object
                .get("steps")
                .ok_or_else(|| mneme_api::ApiError::invalid("steps is required"))?,
        )?;
        let pin_dependencies = optional_record_id_array(
            object,
            "pin_dependencies",
            mneme_memory::playbook::MAX_PLAYBOOK_DEPENDENCIES,
        )?
        .unwrap_or_default();
        let outcome_evidence = optional_record_id_array(
            object,
            "outcome_evidence",
            mneme_memory::playbook::MAX_PLAYBOOK_OUTCOMES,
        )?
        .unwrap_or_default();
        let idempotency_key =
            optional_bounded_str(object, "idempotency_key", MAX_KEY_BYTES)?.map(ToOwned::to_owned);
        Ok(CreateArgs {
            title,
            actor,
            trigger_tags,
            preconditions,
            steps,
            pin_dependencies,
            outcome_evidence,
            idempotency_key,
        })
    }

    fn parse_list(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<ListArgs, mneme_api::ApiError> {
        let include_inactive = match object.get("include_inactive") {
            None => IncludeInactive::ActiveOnly,
            Some(value) => {
                let flag = value.as_bool().ok_or_else(|| {
                    mneme_api::ApiError::invalid("include_inactive must be a boolean")
                })?;
                if flag {
                    IncludeInactive::All
                } else {
                    IncludeInactive::ActiveOnly
                }
            }
        };
        let limit = optional_bounded_u32(object, "limit", DEFAULT_LIST_LIMIT, MAX_LIST_LIMIT)?;
        Ok(ListArgs {
            include_inactive,
            limit,
        })
    }

    fn parse_inspect(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<InspectArgs, mneme_api::ApiError> {
        let playbook_id = required_record_id(object, "playbook_id")?;
        let include_history = match object.get("history") {
            None => IncludeHistory::No,
            Some(value) => {
                let flag = value
                    .as_bool()
                    .ok_or_else(|| mneme_api::ApiError::invalid("history must be a boolean"))?;
                if flag {
                    IncludeHistory::Yes
                } else {
                    IncludeHistory::No
                }
            }
        };
        Ok(InspectArgs {
            playbook_id,
            include_history,
        })
    }

    fn parse_reverify(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<ReverifyArgs, mneme_api::ApiError> {
        let playbook_id = required_record_id(object, "playbook_id")?;
        let actor = optional_bounded_str(object, "actor", MAX_NAME_BYTES)?.map(ToOwned::to_owned);
        let pin_dependencies = optional_record_id_array(
            object,
            "pin_dependencies",
            mneme_memory::playbook::MAX_PLAYBOOK_DEPENDENCIES,
        )?;
        let outcome_evidence = optional_record_id_array(
            object,
            "outcome_evidence",
            mneme_memory::playbook::MAX_PLAYBOOK_OUTCOMES,
        )?;
        let title = optional_bounded_str(
            object,
            "title",
            mneme_memory::playbook::MAX_PLAYBOOK_TITLE_BYTES,
        )?
        .map(ToOwned::to_owned);
        let trigger_tags = optional_string_array(
            object,
            "trigger_tags",
            mneme_memory::playbook::MAX_TRIGGER_FILE_TAGS,
            mneme_memory::playbook::MAX_TAG_BYTES,
        )?;
        let preconditions = optional_string_array(
            object,
            "preconditions",
            mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITIONS,
            mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITION_BYTES,
        )?;
        let steps = match object.get("steps") {
            None => None,
            Some(value) => Some(parse_steps_array(value)?),
        };
        let idempotency_key =
            optional_bounded_str(object, "idempotency_key", MAX_KEY_BYTES)?.map(ToOwned::to_owned);
        Ok(ReverifyArgs {
            playbook_id,
            actor,
            pin_dependencies,
            outcome_evidence,
            title,
            trigger_tags,
            preconditions,
            steps,
            idempotency_key,
        })
    }

    fn parse_steps_array(
        value: &serde_json::Value,
    ) -> Result<Vec<mneme_memory::PlaybookStep>, mneme_api::ApiError> {
        let items = value
            .as_array()
            .ok_or_else(|| mneme_api::ApiError::invalid("steps must be a non-empty array"))?;
        let max_steps = usize::try_from(mneme_memory::playbook::MAX_PLAYBOOK_STEPS)
            .map_err(|_| mneme_api::ApiError::invalid("steps limit out of range"))?;
        if items.is_empty() || items.len() > max_steps {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!(
                    "steps must contain between 1 and {} entries",
                    mneme_memory::playbook::MAX_PLAYBOOK_STEPS
                ),
            ));
        }
        let max_bytes = usize::try_from(mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES)
            .map_err(|_| mneme_api::ApiError::invalid("step byte limit out of range"))?;
        let mut steps = Vec::with_capacity(items.len());
        for entry in items {
            match entry {
                serde_json::Value::String(text) => {
                    let trimmed = text.trim();
                    if trimmed.is_empty() || trimmed.len() > max_bytes {
                        return Err(mneme_api::ApiError::invalid(format!(
                            "step instruction must be non-empty and at most {} bytes",
                            mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES
                        )));
                    }
                    steps.push(mneme_memory::PlaybookStep {
                        instruction: trimmed.to_owned(),
                        verification: None,
                    });
                }
                serde_json::Value::Object(map) => {
                    for key in map.keys() {
                        if key != "instruction" && key != "verification" {
                            return Err(mneme_api::ApiError::invalid(format!(
                                "unsupported step field {key:?}"
                            )));
                        }
                    }
                    let instruction = required_bounded_str(
                        map,
                        "instruction",
                        mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES,
                    )?
                    .to_owned();
                    let verification = optional_bounded_str(
                        map,
                        "verification",
                        mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES,
                    )?
                    .map(ToOwned::to_owned);
                    steps.push(mneme_memory::PlaybookStep {
                        instruction,
                        verification,
                    });
                }
                _ => {
                    return Err(mneme_api::ApiError::invalid(
                        "each step must be a string or an object with instruction and optional verification",
                    ));
                }
            }
        }
        Ok(steps)
    }

    fn required_record_id(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
    ) -> Result<mneme_core::RecordId, mneme_api::ApiError> {
        let hex = object
            .get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                mneme_api::ApiError::invalid(format!("{field} must be a 32-hex record id"))
            })?;
        mneme_core::RecordId::from_hex(hex.trim()).map_err(mneme_api::ApiError::invalid)
    }

    fn optional_record_id_array(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_items: u32,
    ) -> Result<Option<Vec<mneme_core::RecordId>>, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(None);
        };
        let items = value
            .as_array()
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be an array")))?;
        let cap = usize::try_from(max_items)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit out of range")))?;
        if items.len() > cap {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("{field} cannot exceed {max_items} entries"),
            ));
        }
        let mut out = Vec::with_capacity(items.len());
        for entry in items {
            let hex = entry.as_str().ok_or_else(|| {
                mneme_api::ApiError::invalid(format!("{field} entries must be 32-hex record ids"))
            })?;
            let id =
                mneme_core::RecordId::from_hex(hex.trim()).map_err(mneme_api::ApiError::invalid)?;
            out.push(id);
        }
        Ok(Some(out))
    }

    fn optional_string_array(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_items: u32,
        max_bytes: u32,
    ) -> Result<Option<Vec<String>>, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(None);
        };
        let items = value
            .as_array()
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be an array")))?;
        let cap = usize::try_from(max_items)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit out of range")))?;
        if items.len() > cap {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("{field} cannot exceed {max_items} entries"),
            ));
        }
        let max_len = usize::try_from(max_bytes).map_err(|_| {
            mneme_api::ApiError::invalid(format!("{field} byte limit out of range"))
        })?;
        let mut out = Vec::with_capacity(items.len());
        for entry in items {
            let text = entry.as_str().ok_or_else(|| {
                mneme_api::ApiError::invalid(format!("{field} entries must be strings"))
            })?;
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.len() > max_len {
                return Err(mneme_api::ApiError::invalid(format!(
                    "{field} entries must be non-empty and at most {max_bytes} bytes"
                )));
            }
            out.push(trimmed.to_owned());
        }
        Ok(Some(out))
    }

    fn required_bounded_str<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_bytes: u32,
    ) -> Result<&'a str, mneme_api::ApiError> {
        let text = object
            .get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
        let trimmed = text.trim();
        let max_len = usize::try_from(max_bytes)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit out of range")))?;
        if trimmed.is_empty() || trimmed.len() > max_len {
            return Err(mneme_api::ApiError::invalid(format!(
                "{field} must be non-empty and at most {max_bytes} bytes"
            )));
        }
        Ok(trimmed)
    }

    fn optional_bounded_str<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_bytes: u32,
    ) -> Result<Option<&'a str>, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(None);
        };
        let text = value
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
        let trimmed = text.trim();
        let max_len = usize::try_from(max_bytes)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit out of range")))?;
        if trimmed.is_empty() || trimmed.len() > max_len {
            return Err(mneme_api::ApiError::invalid(format!(
                "{field} must be non-empty and at most {max_bytes} bytes"
            )));
        }
        Ok(Some(trimmed))
    }

    fn optional_bounded_u32(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        default: u32,
        max: u32,
    ) -> Result<u32, mneme_api::ApiError> {
        let Some(value) = object.get(field) else {
            return Ok(default);
        };
        let raw = value.as_u64().ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{field} must be a positive integer"))
        })?;
        let parsed = u32::try_from(raw)
            .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds u32 range")))?;
        if parsed == 0 || parsed > max {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("{field} must be between 1 and {max}"),
            ));
        }
        Ok(parsed)
    }

    fn base_properties() -> serde_json::Map<String, serde_json::Value> {
        let mut props = serde_json::Map::new();
        props.insert(
            "contract_version".to_owned(),
            serde_json::json!({
                "type": "integer",
                "const": 1,
                "description": "Required typed-tool contract version. Version 1 is supported."
            }),
        );
        props.insert(
            "request_id".to_owned(),
            serde_json::json!({
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_KEY_BYTES
            }),
        );
        props.insert(
            "scope".to_owned(),
            serde_json::json!({
                "type": "string",
                "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$"
            }),
        );
        props
    }

    fn base_required(
        scope_required: ScopeRequirement,
        extra: &[&'static str],
    ) -> Vec<&'static str> {
        let mut req = vec!["contract_version", "request_id"];
        if scope_required == ScopeRequirement::Required {
            req.push("scope");
        }
        req.extend_from_slice(extra);
        req
    }

    fn step_item_schema() -> serde_json::Value {
        serde_json::json!({
            "oneOf": [
                {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES
                },
                {
                    "type": "object",
                    "properties": {
                        "instruction": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES
                        },
                        "verification": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_STEP_BYTES
                        }
                    },
                    "required": ["instruction"],
                    "additionalProperties": false
                }
            ]
        })
    }

    fn record_id_array_schema(max_items: u32) -> serde_json::Value {
        serde_json::json!({
            "type": "array",
            "maxItems": max_items,
            "items": { "type": "string", "pattern": "^[0-9a-f]{32}$" }
        })
    }

    fn create_tool(scope_required: ScopeRequirement) -> serde_json::Value {
        let mut props = base_properties();
        props.insert(
            "title".to_owned(),
            serde_json::json!({
                "type": "string",
                "minLength": 1,
                "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_TITLE_BYTES
            }),
        );
        props.insert(
            "actor".to_owned(),
            serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
        );
        props.insert(
            "trigger_tags".to_owned(),
            serde_json::json!({
                "type": "array",
                "maxItems": mneme_memory::playbook::MAX_TRIGGER_FILE_TAGS,
                "items": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": mneme_memory::playbook::MAX_TAG_BYTES
                }
            }),
        );
        props.insert(
            "preconditions".to_owned(),
            serde_json::json!({
                "type": "array",
                "maxItems": mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITIONS,
                "items": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITION_BYTES
                }
            }),
        );
        props.insert(
            "steps".to_owned(),
            serde_json::json!({
                "type": "array",
                "minItems": 1,
                "maxItems": mneme_memory::playbook::MAX_PLAYBOOK_STEPS,
                "items": step_item_schema()
            }),
        );
        props.insert(
            "pin_dependencies".to_owned(),
            record_id_array_schema(mneme_memory::playbook::MAX_PLAYBOOK_DEPENDENCIES),
        );
        props.insert(
            "outcome_evidence".to_owned(),
            record_id_array_schema(mneme_memory::playbook::MAX_PLAYBOOK_OUTCOMES),
        );
        props.insert(
            "idempotency_key".to_owned(),
            serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_KEY_BYTES }),
        );
        serde_json::json!({
            "name": TOOL_CREATE,
            "description": "Contract version 1: create a versioned procedural playbook with pinned same-scope dependencies (requires write capability).",
            "inputSchema": {
                "type": "object",
                "properties": serde_json::Value::Object(props),
                "required": base_required(scope_required, &["title", "steps"]),
                "additionalProperties": false
            }
        })
    }

    fn list_tool(scope_required: ScopeRequirement) -> serde_json::Value {
        let mut props = base_properties();
        props.insert(
            "include_inactive".to_owned(),
            serde_json::json!({ "type": "boolean", "default": false }),
        );
        props.insert(
            "limit".to_owned(),
            serde_json::json!({
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIST_LIMIT,
                "default": DEFAULT_LIST_LIMIT
            }),
        );
        serde_json::json!({
            "name": TOOL_LIST,
            "description": "Contract version 1: list procedural playbooks with live eligibility strictly within the authorized scope.",
            "inputSchema": {
                "type": "object",
                "properties": serde_json::Value::Object(props),
                "required": base_required(scope_required, &[]),
                "additionalProperties": false
            }
        })
    }

    fn inspect_tool(scope_required: ScopeRequirement) -> serde_json::Value {
        let mut props = base_properties();
        props.insert(
            "playbook_id".to_owned(),
            serde_json::json!({ "type": "string", "pattern": "^[0-9a-f]{32}$" }),
        );
        props.insert(
            "history".to_owned(),
            serde_json::json!({ "type": "boolean", "default": false }),
        );
        serde_json::json!({
            "name": TOOL_INSPECT,
            "description": "Contract version 1: inspect one procedural playbook, live eligibility, invalidation reasons, and optional revision history strictly within the authorized scope.",
            "inputSchema": {
                "type": "object",
                "properties": serde_json::Value::Object(props),
                "required": base_required(scope_required, &["playbook_id"]),
                "additionalProperties": false
            }
        })
    }

    fn reverify_tool(scope_required: ScopeRequirement) -> serde_json::Value {
        let mut props = base_properties();
        props.insert(
            "playbook_id".to_owned(),
            serde_json::json!({ "type": "string", "pattern": "^[0-9a-f]{32}$" }),
        );
        props.insert(
            "actor".to_owned(),
            serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
        );
        props.insert(
            "pin_dependencies".to_owned(),
            record_id_array_schema(mneme_memory::playbook::MAX_PLAYBOOK_DEPENDENCIES),
        );
        props.insert(
            "outcome_evidence".to_owned(),
            record_id_array_schema(mneme_memory::playbook::MAX_PLAYBOOK_OUTCOMES),
        );
        props.insert(
            "title".to_owned(),
            serde_json::json!({
                "type": "string",
                "minLength": 1,
                "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_TITLE_BYTES
            }),
        );
        props.insert(
            "trigger_tags".to_owned(),
            serde_json::json!({
                "type": "array",
                "maxItems": mneme_memory::playbook::MAX_TRIGGER_FILE_TAGS,
                "items": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": mneme_memory::playbook::MAX_TAG_BYTES
                }
            }),
        );
        props.insert(
            "preconditions".to_owned(),
            serde_json::json!({
                "type": "array",
                "maxItems": mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITIONS,
                "items": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": mneme_memory::playbook::MAX_PLAYBOOK_PRECONDITION_BYTES
                }
            }),
        );
        props.insert(
            "steps".to_owned(),
            serde_json::json!({
                "type": "array",
                "minItems": 1,
                "maxItems": mneme_memory::playbook::MAX_PLAYBOOK_STEPS,
                "items": step_item_schema()
            }),
        );
        props.insert(
            "idempotency_key".to_owned(),
            serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_KEY_BYTES }),
        );
        serde_json::json!({
            "name": TOOL_REVERIFY,
            "description": "Contract version 1: re-verify an existing procedural playbook into its next version with freshly pinned dependencies while preserving history (requires write capability).",
            "inputSchema": {
                "type": "object",
                "properties": serde_json::Value::Object(props),
                "required": base_required(scope_required, &["playbook_id"]),
                "additionalProperties": false
            }
        })
    }
}
