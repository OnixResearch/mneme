//! Policy-tiered scope admission and cross-tier claim promotion (`#69`).
//!
//! Shared by the `mneme scope-policy` CLI subcommands, `mneme agent mcp` (stdio),
//! and the persistent `mnemed` daemon (`Unix` / `HTTP` / `Iroh` MCP).
//!
//! Every tier classification, opt-in admission decision, and cross-tier
//! promotion delegates directly to [`mneme_memory`] and the formally verified
//! kernel functions in [`mneme_kernel::scope_policy`]. Canonical (`HumanGated`)
//! scopes can never opt into automated policy admission, and cross-tier
//! promotion from `WorkingAgent` into `HumanGated` always requires an explicit
//! human decision, authorization on both scopes, and erasure-clean transitive
//! ancestry.

/// Default actor label when CLI callers omit `--actor`.
pub const DEFAULT_ACTOR: &str = "local-operator";
/// Default human review policy label for cross-tier promotion.
pub const DEFAULT_PROMOTION_POLICY: &str = "human-cross-tier-promotion/v1";
/// Maximum UTF-8 byte length for actor and policy labels.
pub const MAX_NAME_BYTES: u32 = 128;
/// Maximum UTF-8 byte length for scope strings, request IDs, and idempotency keys.
pub const MAX_KEY_BYTES: u32 = 256;
/// Maximum UTF-8 byte length for rationale text.
pub const MAX_TEXT_BYTES: u32 = 1_024;
/// Maximum serialized byte size of one MCP scope-policy tool response.
pub const MAX_MCP_RESPONSE_BYTES: u64 = 262_144;

const RECORD_ID_BYTES: usize = 16;
const UNAVAILABLE_ASSERTION_MESSAGE: &str = "assertion not found in scope";

/// Structured error returned by policy-tiered scope admission and promotion.
#[derive(Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ScopePolicyError {
    InvalidInput(String),
    NotFound(String),
    Denied(String),
    Conflict(String),
    Limit(String),
    Store(mneme_store::Failure),
    Memory(mneme_memory::EvidenceError),
}

impl std::fmt::Display for ScopePolicyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScopePolicyError::InvalidInput(msg)
            | ScopePolicyError::NotFound(msg)
            | ScopePolicyError::Denied(msg)
            | ScopePolicyError::Conflict(msg)
            | ScopePolicyError::Limit(msg) => formatter.write_str(msg),
            ScopePolicyError::Store(err) => write!(formatter, "{err}"),
            ScopePolicyError::Memory(err) => write!(formatter, "{err}"),
        }
    }
}

impl ScopePolicyError {
    /// Convert into an API error preserving error classes cleanly and masking
    /// missing or foreign-scope assertions uniformly.
    pub fn into_api_error(self) -> mneme_api::ApiError {
        match self {
            ScopePolicyError::InvalidInput(msg) => mneme_api::ApiError::invalid(msg),
            ScopePolicyError::NotFound(_) => mneme_api::ApiError::missing(),
            ScopePolicyError::Denied(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Denied, msg)
            }
            ScopePolicyError::Conflict(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Conflict, msg)
            }
            ScopePolicyError::Limit(msg) => {
                mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, msg)
            }
            ScopePolicyError::Store(err) => mneme_api::ApiError::from_store(err),
            ScopePolicyError::Memory(err) => mneme_api::ApiError::from_memory(err),
        }
    }
}

/// Canonical wire name for [`mneme_kernel::scope_policy::ScopeTier`].
pub const fn scope_tier_name(tier: mneme_kernel::scope_policy::ScopeTier) -> &'static str {
    match tier {
        mneme_kernel::scope_policy::ScopeTier::HumanGated => "human-gated",
        mneme_kernel::scope_policy::ScopeTier::WorkingAgent => "working-agent",
    }
}

/// Canonical wire name for [`mneme_kernel::scope_policy::ScopeAdmissionOutcome`].
pub const fn admission_outcome_name(
    outcome: mneme_kernel::scope_policy::ScopeAdmissionOutcome,
) -> &'static str {
    match outcome {
        mneme_kernel::scope_policy::ScopeAdmissionOutcome::RequireHumanReview => {
            "require-human-review"
        }
        mneme_kernel::scope_policy::ScopeAdmissionOutcome::AdmitByPolicy { .. } => {
            "admit-by-policy"
        }
        mneme_kernel::scope_policy::ScopeAdmissionOutcome::RefusePolicyViolation => {
            "refuse-policy-violation"
        }
    }
}

/// Deterministic tier classification result for one scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierOutput {
    pub scope: String,
    pub tier: mneme_kernel::scope_policy::ScopeTier,
    pub is_canonical_scope_id: bool,
}

/// Deterministically classify a raw scope string into its governance tier.
///
/// Valid `class:local` scope IDs are classified via [`mneme_memory::scope_tier_for`];
/// raw non-canonical scope names (such as `working:dev` or `canonical`) are
/// classified via [`mneme_memory::scope_tier_for_name`].
pub fn classify_scope_name(raw_scope: &str) -> Result<TierOutput, ScopePolicyError> {
    let scope_text = validate_bounded_label(raw_scope, "scope", MAX_KEY_BYTES)?;
    if let Ok(scope_id) = parse_scope_id(&scope_text) {
        return Ok(classify_scope_id(&scope_id));
    }
    let tier = mneme_memory::scope_tier_for_name(&scope_text);
    Ok(TierOutput {
        scope: scope_text,
        tier,
        is_canonical_scope_id: false,
    })
}

/// Deterministically classify one validated [`mneme_core::ScopeId`].
pub fn classify_scope_id(scope: &mneme_core::ScopeId) -> TierOutput {
    TierOutput {
        scope: scope.to_string(),
        tier: mneme_memory::scope_tier_for(scope),
        is_canonical_scope_id: true,
    }
}

/// JSON representation of a [`TierOutput`].
pub fn tier_json(output: &TierOutput) -> serde_json::Value {
    let policy_eligible = matches!(
        output.tier,
        mneme_kernel::scope_policy::ScopeTier::WorkingAgent
    );
    serde_json::json!({
        "scope": output.scope,
        "tier": scope_tier_name(output.tier),
        "policyAdmissionEligible": policy_eligible,
        "humanGatedOnlyDefault": true,
        "isCanonicalScopeId": output.is_canonical_scope_id,
    })
}

/// Request to evaluate and optionally admit one proposed assertion under an
/// explicit opt-in `AdmissionPolicy::PolicyAdmitted` rule.
#[derive(Clone, Debug)]
pub struct AdmitRequest {
    pub scope: mneme_core::ScopeId,
    pub assertion_id: mneme_core::RecordId,
    pub policy_version: u32,
    pub min_independent_roots: u32,
    pub allow_deterministic_extractor: bool,
    pub allow_verified_tool_outcome: bool,
    pub actor: String,
    pub rationale: Option<String>,
    pub idempotency_key: Option<String>,
}

/// Outcome of evaluating policy-tiered admission for one assertion.
#[derive(Clone, Debug)]
pub struct AdmitOutput {
    pub scope: mneme_core::ScopeId,
    pub tier: mneme_kernel::scope_policy::ScopeTier,
    pub assertion_id: mneme_core::RecordId,
    pub policy_version: u32,
    pub actor: String,
    pub decision_id: Option<mneme_core::RecordId>,
    pub assertion_revision_id: Option<mneme_core::RevisionId>,
    pub report: mneme_memory::PolicyAdmissionReport,
}

impl AdmitOutput {
    /// Whether the kernel authorized and committed automated policy admission.
    pub fn is_admitted(&self) -> bool {
        matches!(
            self.report.outcome,
            mneme_kernel::scope_policy::ScopeAdmissionOutcome::AdmitByPolicy { .. }
        ) && self.report.commit.is_some()
    }
}

/// Evaluate and, if authorized by the Lean-verified kernel, commit policy-tiered
/// admission for `request.assertion_id` in `request.scope`.
pub fn admit_assertion_by_policy(
    workspace: &mut mneme_store::Workspace,
    request: &AdmitRequest,
) -> Result<AdmitOutput, ScopePolicyError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let rationale = request
        .rationale
        .as_deref()
        .map(|text| validate_bounded_text(text, "rationale", MAX_TEXT_BYTES))
        .transpose()?;
    let idempotency_input =
        validate_optional_key(request.idempotency_key.as_deref(), "idempotency_key")?;
    let tier = mneme_memory::scope_tier_for(&request.scope);
    let policy = mneme_kernel::scope_policy::AdmissionPolicy::PolicyAdmitted {
        min_independent_roots: request.min_independent_roots,
        allow_deterministic_extractor: request.allow_deterministic_extractor,
        allow_verified_tool_outcome: request.allow_verified_tool_outcome,
        policy_version: request.policy_version,
    };

    let access = mneme_memory::Access::scopes([request.scope.clone()]);
    let mut engine = mneme_memory::Engine::new(workspace, access);
    engine
        .set_scope_admission_policy(request.scope.clone(), policy)
        .map_err(map_memory_error)?;

    let view = engine.view().map_err(map_memory_error)?;
    let assertion = view
        .assertion(request.assertion_id)
        .map_err(|_| ScopePolicyError::NotFound(UNAVAILABLE_ASSERTION_MESSAGE.to_owned()))?;
    if assertion.record.scope != request.scope {
        return Err(ScopePolicyError::NotFound(
            UNAVAILABLE_ASSERTION_MESSAGE.to_owned(),
        ));
    }

    let seed = derive_admit_seed(
        &request.scope,
        request.assertion_id,
        assertion.record.revision_id,
        request.policy_version,
        idempotency_input.as_deref(),
    );
    let idempotency_key = idempotency_input.unwrap_or_else(|| format!("scope-policy-admit-{seed}"));
    let decision_id = derive_record_id("mneme.scope-policy.admit.decision-id.v1", &seed);
    let decision_revision = derive_revision_id("mneme.scope-policy.admit.decision-rev.v1", &seed);
    let assertion_revision = derive_revision_id("mneme.scope-policy.admit.assertion-rev.v1", &seed);

    let report = engine
        .admit_by_policy(mneme_memory::PolicyAdmissionRequest {
            assertion: request.assertion_id,
            decision_id,
            decision_revision,
            assertion_revision,
            actor: actor.clone(),
            idempotency_key,
            expected_policy_version: request.policy_version,
            rationale,
        })
        .map_err(map_memory_error)?;

    let is_committed = report.commit.is_some();
    Ok(AdmitOutput {
        scope: request.scope.clone(),
        tier,
        assertion_id: request.assertion_id,
        policy_version: request.policy_version,
        actor,
        decision_id: is_committed.then_some(decision_id),
        assertion_revision_id: is_committed.then_some(assertion_revision),
        report,
    })
}

/// JSON representation of an [`AdmitOutput`].
pub fn admit_json(output: &AdmitOutput) -> serde_json::Value {
    let criteria: Vec<&str> = output
        .report
        .matched_criteria
        .iter()
        .map(|criterion| criterion.symbol())
        .collect();
    let evidence = output.report.evidence;
    serde_json::json!({
        "scope": output.scope.to_string(),
        "tier": scope_tier_name(output.tier),
        "assertionId": output.assertion_id.to_hex(),
        "outcome": admission_outcome_name(output.report.outcome),
        "admitted": output.is_admitted(),
        "policyVersion": output.policy_version,
        "matchedCriteria": criteria,
        "evidence": {
            "isDeterministicExtractor": evidence.is_deterministic_extractor,
            "isVerifiedToolOutcome": evidence.is_verified_tool_outcome,
            "independentRootCount": evidence.independent_root_count,
            "isErasureClean": evidence.is_erasure_clean,
            "isConflicted": evidence.is_conflicted,
            "policyVersionMatches": evidence.policy_version_matches,
        },
        "decisionId": output.decision_id.map(mneme_core::RecordId::to_hex),
        "assertionRevisionId": output.assertion_revision_id.map(mneme_core::RevisionId::to_hex),
        "workspaceRevision": output.report.commit.as_ref().map(|commit| commit.revision.to_hex()),
        "sequence": output.report.commit.as_ref().map(|commit| commit.sequence),
        "actor": output.actor,
    })
}

/// Request to promote an assertion across scope governance tiers with an
/// explicit human promotion decision.
#[derive(Clone, Debug)]
pub struct PromoteRequest {
    pub source_scope: mneme_core::ScopeId,
    pub target_scope: mneme_core::ScopeId,
    pub assertion_id: mneme_core::RecordId,
    pub actor: String,
    pub rationale: String,
    pub policy: String,
    pub idempotency_key: Option<String>,
}

/// Outcome of promoting an assertion across scope tiers.
#[derive(Clone, Debug)]
pub struct PromoteOutput {
    pub source_scope: mneme_core::ScopeId,
    pub source_tier: mneme_kernel::scope_policy::ScopeTier,
    pub target_scope: mneme_core::ScopeId,
    pub target_tier: mneme_kernel::scope_policy::ScopeTier,
    pub source_assertion_id: mneme_core::RecordId,
    pub target_assertion_id: mneme_core::RecordId,
    pub target_assertion_revision_id: mneme_core::RevisionId,
    pub decision_id: mneme_core::RecordId,
    pub actor: String,
    pub policy: String,
    pub rationale: String,
    pub workspace_revision: mneme_core::WorkspaceRevisionId,
    pub sequence: u64,
}

/// Promote `request.assertion_id` from `request.source_scope` into
/// `request.target_scope` through [`mneme_memory::Engine::promote_claim_across_tiers`].
pub fn promote_claim(
    workspace: &mut mneme_store::Workspace,
    request: &PromoteRequest,
) -> Result<PromoteOutput, ScopePolicyError> {
    let actor = validate_bounded_label(&request.actor, "actor", MAX_NAME_BYTES)?;
    let rationale = validate_bounded_text(&request.rationale, "rationale", MAX_TEXT_BYTES)?;
    let policy = validate_bounded_label(&request.policy, "policy", MAX_NAME_BYTES)?;
    let idempotency_input =
        validate_optional_key(request.idempotency_key.as_deref(), "idempotency_key")?;

    let source_tier = mneme_memory::scope_tier_for(&request.source_scope);
    let target_tier = mneme_memory::scope_tier_for(&request.target_scope);
    let access =
        mneme_memory::Access::scopes([request.source_scope.clone(), request.target_scope.clone()]);
    let mut engine = mneme_memory::Engine::new(workspace, access);

    let view = engine.view().map_err(map_memory_error)?;
    let source = view
        .assertion(request.assertion_id)
        .map_err(|_| ScopePolicyError::NotFound(UNAVAILABLE_ASSERTION_MESSAGE.to_owned()))?;
    if source.record.scope != request.source_scope {
        return Err(ScopePolicyError::NotFound(
            UNAVAILABLE_ASSERTION_MESSAGE.to_owned(),
        ));
    }

    let seed = derive_promote_seed(&PromoteSeedInput {
        source_scope: &request.source_scope,
        target_scope: &request.target_scope,
        source_assertion_id: request.assertion_id,
        source_revision_id: source.record.revision_id,
        workspace_revision: view.revision(),
        actor: &actor,
        policy: &policy,
        rationale: &rationale,
        idempotency_key: idempotency_input.as_deref(),
    });
    let idempotency_key =
        idempotency_input.unwrap_or_else(|| format!("scope-policy-promote-{seed}"));
    let target_assertion_id = derive_record_id("mneme.scope-policy.promote.target-id.v1", &seed);
    let target_assertion_revision =
        derive_revision_id("mneme.scope-policy.promote.target-rev.v1", &seed);
    let decision_id = derive_record_id("mneme.scope-policy.promote.decision-id.v1", &seed);
    let decision_revision = derive_revision_id("mneme.scope-policy.promote.decision-rev.v1", &seed);
    let accepted_revision = derive_revision_id("mneme.scope-policy.promote.accepted-rev.v1", &seed);

    let commit = engine
        .promote_claim_across_tiers(mneme_memory::CrossTierPromotionRequest {
            source_assertion: request.assertion_id,
            target_scope: request.target_scope.clone(),
            target_assertion_id,
            target_assertion_revision,
            actor: actor.clone(),
            idempotency_key,
            human_decision: Some(mneme_memory::HumanPromotionDecision {
                decision_id,
                decision_revision,
                accepted_revision,
                policy: policy.clone(),
                rationale: rationale.clone(),
            }),
        })
        .map_err(map_memory_error)?;

    Ok(PromoteOutput {
        source_scope: request.source_scope.clone(),
        source_tier,
        target_scope: request.target_scope.clone(),
        target_tier,
        source_assertion_id: request.assertion_id,
        target_assertion_id,
        target_assertion_revision_id: accepted_revision,
        decision_id,
        actor,
        policy,
        rationale,
        workspace_revision: commit.revision,
        sequence: commit.sequence,
    })
}

/// JSON representation of a [`PromoteOutput`].
pub fn promote_json(output: &PromoteOutput) -> serde_json::Value {
    serde_json::json!({
        "sourceScope": output.source_scope.to_string(),
        "sourceTier": scope_tier_name(output.source_tier),
        "targetScope": output.target_scope.to_string(),
        "targetTier": scope_tier_name(output.target_tier),
        "sourceAssertionId": output.source_assertion_id.to_hex(),
        "targetAssertionId": output.target_assertion_id.to_hex(),
        "targetAssertionRevisionId": output.target_assertion_revision_id.to_hex(),
        "decisionId": output.decision_id.to_hex(),
        "actor": output.actor,
        "policy": output.policy,
        "rationale": output.rationale,
        "workspaceRevision": output.workspace_revision.to_hex(),
        "sequence": output.sequence,
    })
}

fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("unknown scope class {class}"))?;
    mneme_core::ScopeId::new(class, local).map_err(str::to_owned)
}

fn validate_bounded_label(
    text: &str,
    field: &str,
    max_bytes: u32,
) -> Result<String, ScopePolicyError> {
    let trimmed = text.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| ScopePolicyError::InvalidInput(format!("{field} limit out of range")))?;
    if trimmed.is_empty()
        || trimmed != text
        || trimmed.len() > max_len
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(ScopePolicyError::InvalidInput(format!(
            "{field} must be non-empty, trimmed, at most {max_bytes} bytes, and contain no whitespace or control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

fn validate_bounded_text(
    text: &str,
    field: &str,
    max_bytes: u32,
) -> Result<String, ScopePolicyError> {
    let trimmed = text.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| ScopePolicyError::InvalidInput(format!("{field} limit out of range")))?;
    if trimmed.is_empty() || trimmed.len() > max_len {
        return Err(ScopePolicyError::InvalidInput(format!(
            "{field} must be non-empty and at most {max_bytes} bytes"
        )));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(ScopePolicyError::InvalidInput(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_key(
    key: Option<&str>,
    field: &str,
) -> Result<Option<String>, ScopePolicyError> {
    match key {
        None => Ok(None),
        Some(text) => validate_bounded_label(text, field, MAX_KEY_BYTES).map(Some),
    }
}

fn map_memory_error(error: mneme_memory::EvidenceError) -> ScopePolicyError {
    match error {
        mneme_memory::EvidenceError::Store(failure) => ScopePolicyError::Store(failure),
        mneme_memory::EvidenceError::Missing { .. } => {
            ScopePolicyError::NotFound(UNAVAILABLE_ASSERTION_MESSAGE.to_owned())
        }
        mneme_memory::EvidenceError::Policy(msg) => ScopePolicyError::Denied(msg),
        mneme_memory::EvidenceError::Invalid(msg) => ScopePolicyError::InvalidInput(msg),
        err @ (mneme_memory::EvidenceError::InvalidRecord { .. }
        | mneme_memory::EvidenceError::Validation(_)
        | mneme_memory::EvidenceError::Truncated) => ScopePolicyError::Memory(err),
    }
}

fn derive_admit_seed(
    scope: &mneme_core::ScopeId,
    assertion_id: mneme_core::RecordId,
    assertion_revision: mneme_core::RevisionId,
    policy_version: u32,
    idempotency_key: Option<&str>,
) -> String {
    let digest = mneme_core::request_fingerprint(&mneme_core::Value::record_named(
        "scope-policy-admit-seed-v1",
        vec![
            scope.to_value(),
            assertion_id.to_value(),
            assertion_revision.to_value(),
            mneme_core::Value::integer(i64::from(policy_version)),
            mneme_core::Value::string(idempotency_key.unwrap_or("")),
        ],
    ));
    digest.to_hex()
}

struct PromoteSeedInput<'a> {
    source_scope: &'a mneme_core::ScopeId,
    target_scope: &'a mneme_core::ScopeId,
    source_assertion_id: mneme_core::RecordId,
    source_revision_id: mneme_core::RevisionId,
    workspace_revision: mneme_core::WorkspaceRevisionId,
    actor: &'a str,
    policy: &'a str,
    rationale: &'a str,
    idempotency_key: Option<&'a str>,
}

fn derive_promote_seed(input: &PromoteSeedInput<'_>) -> String {
    let revision_value = match input.idempotency_key {
        Some(key) => mneme_core::Value::string(key),
        None => input.workspace_revision.to_value(),
    };
    let digest = mneme_core::request_fingerprint(&mneme_core::Value::record_named(
        "scope-policy-promote-seed-v1",
        vec![
            input.source_scope.to_value(),
            input.target_scope.to_value(),
            input.source_assertion_id.to_value(),
            input.source_revision_id.to_value(),
            revision_value,
            mneme_core::Value::string(input.actor),
            mneme_core::Value::string(input.policy),
            mneme_core::Value::string(input.rationale),
        ],
    ));
    digest.to_hex()
}

fn derive_record_id(domain: &str, seed: &str) -> mneme_core::RecordId {
    let digest = mneme_core::request_fingerprint(&mneme_core::Value::record_named(
        domain,
        vec![mneme_core::Value::string(seed)],
    ));
    let mut bytes = [0_u8; RECORD_ID_BYTES];
    bytes.copy_from_slice(&digest.as_bytes()[..RECORD_ID_BYTES]);
    mneme_core::RecordId::from_bytes(bytes)
}

fn derive_revision_id(domain: &str, seed: &str) -> mneme_core::RevisionId {
    let digest = mneme_core::request_fingerprint(&mneme_core::Value::record_named(
        domain,
        vec![mneme_core::Value::string(seed)],
    ));
    let mut bytes = [0_u8; RECORD_ID_BYTES];
    bytes.copy_from_slice(&digest.as_bytes()[..RECORD_ID_BYTES]);
    mneme_core::RevisionId::from_bytes(bytes)
}

/// Typed MCP tool parsing, JSON Schemas, and execution for `mneme_scope_tier`
/// and `mneme_promote_claim` (`#69`).
pub mod mcp {
    use super::{
        DEFAULT_PROMOTION_POLICY, MAX_KEY_BYTES, MAX_MCP_RESPONSE_BYTES, MAX_NAME_BYTES,
        MAX_TEXT_BYTES, PromoteRequest, ScopePolicyError, classify_scope_id, promote_claim,
        promote_json, tier_json,
    };
    use crate::branches::mcp::{ScopeBinding, ScopeRequirement};

    const CONTRACT_VERSION: u64 = 1;

    /// MCP tool name for deterministic scope governance tier lookup (`ReadOnly`).
    pub const TOOL_SCOPE_TIER: &str = "mneme_scope_tier";
    /// MCP tool name for explicit human cross-tier claim promotion (`SyncPush`).
    pub const TOOL_PROMOTE_CLAIM: &str = "mneme_promote_claim";

    /// Whether `name` is one of the Wave 8 `#69` scope-policy MCP tools.
    pub fn is_tool(name: &str) -> bool {
        matches!(name, TOOL_SCOPE_TIER | TOOL_PROMOTE_CLAIM)
    }

    /// Validated `mneme_scope_tier` MCP call.
    #[derive(Clone, Debug)]
    pub struct ParsedScopeTierCall {
        pub request_id: String,
        pub scope: mneme_core::ScopeId,
    }

    /// Validated `mneme_promote_claim` MCP call.
    #[derive(Clone, Debug)]
    pub struct ParsedPromoteClaimCall {
        pub request_id: String,
        pub source_scope: mneme_core::ScopeId,
        pub target_scope: mneme_core::ScopeId,
        pub assertion_id: mneme_core::RecordId,
        pub actor: String,
        pub rationale: String,
        pub policy: String,
        pub idempotency_key: Option<String>,
    }

    /// Validated scope-policy MCP tool call.
    #[derive(Clone, Debug)]
    #[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
    pub enum ParsedScopePolicyCall {
        ScopeTier(ParsedScopeTierCall),
        PromoteClaim(ParsedPromoteClaimCall),
    }

    impl ParsedScopePolicyCall {
        /// Whether this call mutates workspace state and requires `SyncPush`.
        pub const fn is_write(&self) -> bool {
            match self {
                ParsedScopePolicyCall::ScopeTier(_) => false,
                ParsedScopePolicyCall::PromoteClaim(_) => true,
            }
        }
    }

    /// Bounded JSON reply returned by one scope-policy MCP tool call.
    #[derive(Clone, Debug)]
    pub struct ScopePolicyReply {
        pub text: String,
        pub ok: bool,
    }

    const SCOPE_TIER_FIELDS: &[&str] = &["contract_version", "request_id", "scope"];
    const PROMOTE_CLAIM_FIELDS: &[&str] = &[
        "contract_version",
        "request_id",
        "source_scope",
        "target_scope",
        "assertion_id",
        "actor",
        "rationale",
        "policy",
        "idempotency_key",
    ];

    /// Validate and parse one scope-policy MCP tool call before opening storage.
    pub fn parse_call(
        name: &str,
        arguments: Option<&serde_json::Value>,
        binding: ScopeBinding<'_>,
    ) -> Result<ParsedScopePolicyCall, mneme_api::ApiError> {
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
        let request_id = required_bounded_label(object, "request_id", MAX_KEY_BYTES)?;
        match name {
            TOOL_SCOPE_TIER => {
                let scope = resolve_scope(object, binding)?;
                Ok(ParsedScopePolicyCall::ScopeTier(ParsedScopeTierCall {
                    request_id,
                    scope,
                }))
            }
            TOOL_PROMOTE_CLAIM => parse_promote_claim(request_id, object),
            _ => Err(mneme_api::ApiError::invalid(format!(
                "unknown scope-policy MCP tool {name:?}"
            ))),
        }
    }

    /// Execute one read-only `mneme_scope_tier` call for an authorized scope.
    pub fn execute_read(
        call: &ParsedScopeTierCall,
    ) -> Result<ScopePolicyReply, mneme_api::ApiError> {
        let output = classify_scope_id(&call.scope);
        let mut body = tier_json(&output);
        if let Some(map) = body.as_object_mut() {
            map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
        }
        encode_bounded(&body)
    }

    /// Execute one mutating `mneme_promote_claim` call requiring actor binding
    /// to the authenticated session principal and clean transitive ancestry.
    pub fn execute_write(
        workspace: &mut mneme_store::Workspace,
        principal: &str,
        call: &ParsedPromoteClaimCall,
    ) -> Result<ScopePolicyReply, mneme_api::ApiError> {
        if call.actor != principal {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Denied,
                "actor must match the authenticated session principal",
            ));
        }
        let promoted = promote_claim(
            workspace,
            &PromoteRequest {
                source_scope: call.source_scope.clone(),
                target_scope: call.target_scope.clone(),
                assertion_id: call.assertion_id,
                actor: principal.to_owned(),
                rationale: call.rationale.clone(),
                policy: call.policy.clone(),
                idempotency_key: call.idempotency_key.clone(),
            },
        )
        .map_err(ScopePolicyError::into_api_error)?;
        let mut body = promote_json(&promoted);
        if let Some(map) = body.as_object_mut() {
            map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
        }
        encode_bounded(&body)
    }

    /// JSON Schemas for `mneme_scope_tier` and `mneme_promote_claim` advertised by `tools/list`.
    pub fn tools(scope_required: ScopeRequirement) -> Vec<serde_json::Value> {
        vec![scope_tier_tool(scope_required), promote_claim_tool()]
    }

    fn parse_promote_claim(
        request_id: String,
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<ParsedScopePolicyCall, mneme_api::ApiError> {
        let source_scope = parse_scope_label(required_str(object, "source_scope")?)?;
        let target_scope = parse_scope_label(required_str(object, "target_scope")?)?;
        let assertion_hex = required_str(object, "assertion_id")?;
        let assertion_id =
            mneme_core::RecordId::from_hex(assertion_hex).map_err(mneme_api::ApiError::invalid)?;
        let actor = required_bounded_label(object, "actor", MAX_NAME_BYTES)?;
        let rationale = required_bounded_text(object, "rationale", MAX_TEXT_BYTES)?;
        let policy = match object.get("policy") {
            None => DEFAULT_PROMOTION_POLICY.to_owned(),
            Some(_) => required_bounded_label(object, "policy", MAX_NAME_BYTES)?,
        };
        let idempotency_key = match object.get("idempotency_key") {
            None => None,
            Some(_) => Some(required_bounded_label(
                object,
                "idempotency_key",
                MAX_KEY_BYTES,
            )?),
        };
        Ok(ParsedScopePolicyCall::PromoteClaim(
            ParsedPromoteClaimCall {
                request_id,
                source_scope,
                target_scope,
                assertion_id,
                actor,
                rationale,
                policy,
                idempotency_key,
            },
        ))
    }

    fn allowed_fields(name: &str) -> Result<&'static [&'static str], mneme_api::ApiError> {
        match name {
            TOOL_SCOPE_TIER => Ok(SCOPE_TIER_FIELDS),
            TOOL_PROMOTE_CLAIM => Ok(PROMOTE_CLAIM_FIELDS),
            _ => Err(mneme_api::ApiError::invalid(format!(
                "unknown scope-policy MCP tool {name:?}"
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
        super::parse_scope_id(text).map_err(mneme_api::ApiError::invalid)
    }

    fn required_str<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        field: &str,
    ) -> Result<&'a str, mneme_api::ApiError> {
        object
            .get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))
    }

    fn required_bounded_label(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_bytes: u32,
    ) -> Result<String, mneme_api::ApiError> {
        let text = required_str(object, field)?;
        super::validate_bounded_label(text, field, max_bytes)
            .map_err(ScopePolicyError::into_api_error)
    }

    fn required_bounded_text(
        object: &serde_json::Map<String, serde_json::Value>,
        field: &str,
        max_bytes: u32,
    ) -> Result<String, mneme_api::ApiError> {
        let text = required_str(object, field)?;
        super::validate_bounded_text(text, field, max_bytes)
            .map_err(ScopePolicyError::into_api_error)
    }

    fn encode_bounded(
        payload: &serde_json::Value,
    ) -> Result<ScopePolicyReply, mneme_api::ApiError> {
        let text = serde_json::to_string(payload).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Failed,
                "cannot encode scope-policy response",
            )
        })?;
        let bytes = u64::try_from(text.len()).map_err(|_| {
            mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                "scope-policy response length is out of range",
            )
        })?;
        if bytes > MAX_MCP_RESPONSE_BYTES {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!(
                    "scope-policy response exceeds maximum bounded size of {MAX_MCP_RESPONSE_BYTES} bytes"
                ),
            ));
        }
        Ok(ScopePolicyReply { text, ok: true })
    }

    fn scope_schema(description: &str) -> serde_json::Value {
        serde_json::json!({
            "type": "string",
            "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$",
            "description": description
        })
    }

    fn contract_version_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "integer",
            "const": CONTRACT_VERSION,
            "description": "Required typed-tool contract version. Version 1 is supported; other versions receive a structured unsupported-version result."
        })
    }

    fn scope_tier_tool(scope_required: ScopeRequirement) -> serde_json::Value {
        let mut required = vec!["contract_version", "request_id"];
        if matches!(scope_required, ScopeRequirement::Required) {
            required.push("scope");
        }
        serde_json::json!({
            "name": TOOL_SCOPE_TIER,
            "description": "Contract version 1: read-only deterministic governance tier lookup (`human-gated` vs `working-agent`) for an authorized scope (#69).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contract_version": contract_version_schema(),
                    "request_id": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_KEY_BYTES,
                        "description": "Stable caller request identity."
                    },
                    "scope": scope_schema("Authorized class:local scope label to classify.")
                },
                "required": required,
                "additionalProperties": false
            }
        })
    }

    fn promote_claim_tool() -> serde_json::Value {
        serde_json::json!({
            "name": TOOL_PROMOTE_CLAIM,
            "description": "Contract version 1: explicit human cross-tier claim promotion (`WorkingAgent` -> `HumanGated` or across authorized scopes) with full transitive erasure cleanliness verification (#69).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contract_version": contract_version_schema(),
                    "request_id": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_KEY_BYTES,
                        "description": "Stable caller request identity."
                    },
                    "source_scope": scope_schema("Authorized source class:local scope holding the assertion."),
                    "target_scope": scope_schema("Authorized target class:local scope receiving the promoted assertion."),
                    "assertion_id": {
                        "type": "string",
                        "pattern": "^[0-9a-f]{32}$",
                        "description": "Canonical lowercase 32-hex source assertion record id."
                    },
                    "actor": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_NAME_BYTES,
                        "description": "Explicit human actor principal (must match the authenticated session principal)."
                    },
                    "rationale": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_TEXT_BYTES,
                        "description": "Explicit human promotion rationale recorded on the target acceptance decision."
                    },
                    "policy": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_NAME_BYTES,
                        "default": DEFAULT_PROMOTION_POLICY,
                        "description": "Optional human governance policy identifier recorded on the decision."
                    },
                    "idempotency_key": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_KEY_BYTES,
                        "description": "Optional explicit idempotency key for the promotion commit."
                    }
                },
                "required": [
                    "contract_version",
                    "request_id",
                    "source_scope",
                    "target_scope",
                    "assertion_id",
                    "actor",
                    "rationale"
                ],
                "additionalProperties": false
            }
        })
    }
}
