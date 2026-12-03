//! Wire-shape DTOs owned by the Global-Workspace read port.
//!
//! The read pipeline builds these values and serializes them in declaration
//! order; field order is part of the `mneme.global-workspace-bundle.v1`
//! contract and must not be rearranged.

/// Metadata-only marker noting a retracted/superseded related claim or withdrawn source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct RecentRetractionFlag {
    pub kind: String,
    pub retracted_claim_id: Option<String>,
    pub retracted_source_id: Option<String>,
    pub subject_id: String,
    pub predicate: String,
    pub recorded_at: String,
}

/// Explicit valid-time window of an active claim.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ValidTimeInfo {
    pub kind: String,
    pub start: Option<String>,
    pub end: Option<String>,
}

/// Read-only Subjective Logic binomial opinion `{ b, d, u, a, conflict }` projected
/// from exact `RootIdentity`-partitioned rational evidence counts.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceOpinion {
    pub b: f64,
    pub d: f64,
    pub u: f64,
    pub a: f64,
    pub conflict: f64,
}

impl Default for WorkspaceOpinion {
    fn default() -> Self {
        let vacuous = mneme_memory::Opinion::vacuous();
        WorkspaceOpinion {
            b: vacuous.b(),
            d: vacuous.d(),
            u: vacuous.u(),
            a: vacuous.a(),
            conflict: vacuous.conflict(),
        }
    }
}

/// Read-only ASPIC+ grounded argumentation verdict attached to a workspace claim.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceArgumentationVerdict {
    pub status: String,
    #[serde(skip_serializing_if = "Vec::is_empty", default = "Vec::new")]
    pub defeats: Vec<String>,
}

impl Default for WorkspaceArgumentationVerdict {
    fn default() -> Self {
        WorkspaceArgumentationVerdict {
            status: "in".to_owned(),
            defeats: Vec::new(),
        }
    }
}

/// One active, non-retracted, source-attributed claim in the narrow workspace bundle.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceClaimItem {
    pub claim_id: String,
    pub revision_id: String,
    pub subject_id: String,
    pub predicate: String,
    pub claim_text: String,
    pub stance: String,
    pub lifecycle: String,
    pub scope: String,
    pub timestamp: String,
    pub valid_time: ValidTimeInfo,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salience_activation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independent_event_count: Option<u64>,
    pub text_truncated: bool,
    pub source_refs: Vec<crate::globalworkspace::SourceRef>,
    pub conflict_flags: Vec<super::support::ConflictFlag>,
    pub recent_retraction_flags: Vec<RecentRetractionFlag>,
    #[serde(default)]
    pub argumentation: WorkspaceArgumentationVerdict,
    #[serde(default)]
    pub opinion: WorkspaceOpinion,
}

/// Compact deterministic JSON bundle (`mneme.global-workspace-bundle.v1`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceBundle {
    pub schema: String,
    pub non_claims: String,
    pub workspace_revision: String,
    pub eligibility_generation: u64,
    pub query: String,
    pub scope: Option<String>,
    pub at: String,
    pub budget: super::support::WorkspaceBudget,
    pub epistemic_summary: super::support::EpistemicSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abstention_signal: Option<super::support::AbstentionSignal>,
    pub items: Vec<WorkspaceClaimItem>,
}

/// Verified bundle paired with its exact compact UTF-8 JSON bytes (`<= max_bytes`).
#[derive(Clone, Debug, PartialEq)]
pub struct BoundedWorkspaceBundle {
    pub bundle: WorkspaceBundle,
    pub serialized_json: String,
}
