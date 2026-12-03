//! Shared value and error types for the Global-Workspace read and write ports.

/// Source attribution reference attached to returned workspace claims and validation receipts.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceRef {
    pub evidence_id: String,
    pub source_id: String,
    pub source_revision: String,
    pub availability: String,
    pub content_digest: Option<String>,
}

/// Errors produced by the Global-Workspace read and provisional-consolidation write ports.
///
/// Deliberately closed: `Display` maps every variant to its exact message, so a
/// new failure mode must define its user-facing text at that site.
#[derive(Clone, Debug, PartialEq, Eq)]
// Each error variant must have an explicit reported diagnosis.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum WorkspaceError {
    InvalidInput(String),
    BudgetTooSmall {
        min_bytes: u64,
        max_bytes: u64,
    },
    /// The result must be discarded because its eligibility generation is stale.
    StaleEligibility {
        pinned: u64,
        current: u64,
    },
    NotFound(String),
    PolicyRefused(String),
    Store(String),
    Memory(String),
    Recall(String),
    Serialization(String),
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkspaceError::InvalidInput(message) => write!(formatter, "invalid input: {message}"),
            WorkspaceError::BudgetTooSmall {
                min_bytes,
                max_bytes,
            } => write!(
                formatter,
                "max_bytes ({max_bytes}) is smaller than the minimal workspace bundle ({min_bytes} bytes)"
            ),
            WorkspaceError::StaleEligibility { pinned, current } => write!(
                formatter,
                "workspace eligibility generation changed from {pinned} to {current}; rerun the query"
            ),
            WorkspaceError::NotFound(message) => write!(formatter, "not found: {message}"),
            WorkspaceError::PolicyRefused(message) => {
                write!(formatter, "policy refused: {message}")
            }
            WorkspaceError::Store(message) => write!(formatter, "store error: {message}"),
            WorkspaceError::Memory(message) => write!(formatter, "memory error: {message}"),
            WorkspaceError::Recall(message) => write!(formatter, "recall error: {message}"),
            WorkspaceError::Serialization(message) => {
                write!(formatter, "serialization error: {message}")
            }
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// Parse one `<class>:<local>` scope identifier.
pub fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, WorkspaceError> {
    let (class, local) = text.split_once(':').ok_or_else(|| {
        WorkspaceError::InvalidInput(format!("scope {text:?} must use <class>:<local> syntax"))
    })?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| WorkspaceError::InvalidInput(format!("unknown scope class {class:?}")))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| WorkspaceError::InvalidInput(message.to_owned()))
}
