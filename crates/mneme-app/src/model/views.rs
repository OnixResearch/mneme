//! Bounded read models shared by the desktop workspace and its adapters.

pub mod audit;

pub mod entities;

pub mod epistemics;

pub mod limits;

pub mod persistence;

pub mod relations;

pub mod runtime;

pub mod search;

pub mod tables;

/// Rule version for a direct workspace view (no derived rule bundle is used).
pub const VIEW_RULE_VERSION: &str = "none";
/// Index version for direct canonical reads (no persisted search index is used).
pub const VIEW_INDEX_VERSION: &str = "direct-workspace";

/// Shared state identifying one authorized view of canonical data.
///
/// A panel may be cached only with this exact metadata. A revision, scope,
/// schema/rule/index version, or eligibility-generation difference makes the
/// cached panel unavailable until it is rebuilt from the current workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewMetadata {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub scope: mneme_core::ScopeId,
    pub schema_version: u32,
    pub rule_version: String,
    pub index_version: String,
}

impl ViewMetadata {
    pub fn capture(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
    ) -> Result<Self, super::UiError> {
        Ok(ViewMetadata {
            revision: workspace.current_revision()?,
            generation: workspace.eligibility_generation()?,
            scope: scope.clone(),
            schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
            rule_version: VIEW_RULE_VERSION.to_owned(),
            index_version: VIEW_INDEX_VERSION.to_owned(),
        })
    }

    pub(crate) fn from_snapshot(
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
    ) -> Self {
        ViewMetadata {
            revision: snapshot.revision,
            generation: snapshot.eligibility_generation,
            scope: scope.clone(),
            schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
            rule_version: VIEW_RULE_VERSION.to_owned(),
            index_version: VIEW_INDEX_VERSION.to_owned(),
        }
    }
}
