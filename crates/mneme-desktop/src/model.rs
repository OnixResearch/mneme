//! Application-owned workspace state: drafts, canonical reads, and typed intents.
// test/fixture code fails by panic, not a production path

use serde::{Deserialize, Serialize};

mod drafts;
pub use drafts::{Draft, DraftArtifact, DraftCandidate, DraftInventory};

/// Rule version for a direct workspace view (no derived rule bundle is used).
pub const VIEW_RULE_VERSION: &str = "none";
/// Index version for direct canonical reads (no persisted search index is used).
pub const VIEW_INDEX_VERSION: &str = "direct-workspace";

/// Stable projection/component identity. It is intentionally not a canonical ID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProjectionId(pub String);

/// A canonical selection plus the projection/revision that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
}

/// A projected entity in the Rats adapter snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedEntity {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub label: String,
    pub editable_properties: Vec<PropertyControl>,
}

/// A typed property control. Unsupported types are shown read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyControl {
    pub name: String,
    pub value: mneme_core::Value,
    pub editable: bool,
    pub reason: Option<String>,
}

impl PropertyControl {
    fn from_value(name: String, value: mneme_core::Value) -> Self {
        let is_editable = editable_scalar(&value);
        PropertyControl {
            name,
            value,
            editable: is_editable,
            reason: if is_editable {
                None
            } else {
                Some("unsupported typed value; inspect as data, not an editable string".to_owned())
            },
        }
    }
}

/// One bounded, revision-labelled application projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceProjection {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub scope: mneme_core::ScopeId,
    pub schema_version: u32,
    pub rule_version: String,
    pub index_version: String,
    pub entities: Vec<ProjectedEntity>,
}

/// The maximum number of rows returned by one table query.
pub const TABLE_MAX_LIMIT: usize = 50;
/// The default table page size.
pub const TABLE_DEFAULT_LIMIT: usize = 10;
/// The maximum accepted filter length, counted in Unicode scalar values.
pub const TABLE_MAX_FILTER_CHARS: usize = 128;

/// Stable identity of a table column. Authored and computed columns use
/// different id namespaces even when their labels match.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TableColumnKind {
    AuthoredProperty,
    BoundDocuments,
}

/// One table column advertised by a bounded query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub id: String,
    pub label: String,
    pub kind: TableColumnKind,
}

/// An explicit authored-cell to property-command mapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCellMapping {
    pub entity: mneme_core::RecordId,
    pub property: String,
}

/// One rendered table cell. Mapping is present only for an authored scalar
/// property; computed cells and unsupported values stay read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    pub column: String,
    pub display: String,
    pub typed: Option<mneme_core::Value>,
    pub mapping: Option<TableCellMapping>,
    pub explanation: Option<String>,
}

impl TableCell {
    /// Parse user text using the existing typed value, never by implicit
    /// string coercion. Unsupported or absent values are read-only.
    pub fn value_from_text(&self, text: &str) -> Result<mneme_core::Value, UiError> {
        match self.typed.as_ref() {
            Some(mneme_core::Value::String(_)) => Ok(mneme_core::Value::string(text.to_owned())),
            Some(mneme_core::Value::Boolean(_)) => match text.trim() {
                "true" => Ok(mneme_core::Value::Boolean(true)),
                "false" => Ok(mneme_core::Value::Boolean(false)),
                _ => Err(UiError::State(
                    "boolean cell value must be true or false".to_owned(),
                )),
            },
            Some(mneme_core::Value::SignedInteger(_)) => text
                .trim()
                .parse::<num_bigint::BigInt>()
                .map(mneme_core::Value::integer)
                .map_err(|_| {
                    UiError::State("integer cell value is not a decimal integer".to_owned())
                }),
            Some(mneme_core::Value::Double(_)) => text
                .trim()
                .parse::<f64>()
                .map(mneme_core::Value::double)
                .map_err(|_| UiError::State("double cell value is not a number".to_owned())),
            _ => Err(UiError::State(
                "cell has no editable typed value".to_owned(),
            )),
        }
    }
}

/// A stable row with its canonical and component identities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub label: String,
    pub cells: Vec<TableCell>,
}

/// A bounded filter over the visible row label and cell text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableFilter {
    pub text: String,
}

/// A deterministic sort over one stable column id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSort {
    pub column: String,
    pub descending: bool,
}

/// One bounded table request. Ordering coverage is never upgraded to a global
/// claim merely because a page happens to contain every row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableQuery {
    pub offset: usize,
    pub limit: usize,
    pub filter: Option<TableFilter>,
    pub sort: Option<TableSort>,
}

impl Default for TableQuery {
    fn default() -> Self {
        TableQuery {
            offset: 0,
            limit: TABLE_DEFAULT_LIMIT,
            filter: None,
            sort: None,
        }
    }
}

/// The ordering evidence attached to a table page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderingCoverage {
    /// The displayed order was computed over the loaded page only.
    LoadedPage,
    /// The displayed order was computed over every row the query matched, so it
    /// is the same order the next page of the same query would continue.
    FullResult,
}

/// One bounded, revision-labelled table page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    pub metadata: ViewMetadata,
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    pub total_matching: usize,
    pub offset: usize,
    pub limit: usize,
    pub ordering: OrderingCoverage,
}

impl TablePage {
    /// Human-readable coverage. Explicitly says ordering is page-local.
    pub fn coverage_label(&self) -> String {
        let end = self.offset.saturating_add(self.rows.len());
        let ordering = match self.ordering {
            OrderingCoverage::LoadedPage => "ordering covers loaded page only",
            OrderingCoverage::FullResult => "ordering covers the full query result",
        };
        format!(
            "loaded rows {}..{end} of {} matching (page size {}) · {ordering}",
            self.offset, self.total_matching, self.limit
        )
    }

    /// The exact cell selected by stable row and column ids.
    pub fn cell(&self, row: mneme_core::RecordId, column: &str) -> Option<&TableCell> {
        self.rows
            .iter()
            .find(|candidate| candidate.canonical == row)
            .and_then(|row| row.cells.iter().find(|cell| cell.column == column))
    }
}

/// Default graph node bound.
pub const GRAPH_DEFAULT_NODES: usize = 25;
/// Maximum graph nodes returned by one query.
pub const GRAPH_MAX_NODES: usize = 100;
/// Default graph edge bound.
pub const GRAPH_DEFAULT_EDGES: usize = 50;
/// Maximum graph edges returned by one query.
pub const GRAPH_MAX_EDGES: usize = 200;
/// Default graph traversal depth.
pub const GRAPH_DEFAULT_DEPTH: usize = 3;
/// Maximum graph traversal depth.
pub const GRAPH_MAX_DEPTH: usize = 8;

/// One bounded graph request rooted at an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphQuery {
    pub root: mneme_core::RecordId,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_depth: usize,
}

impl GraphQuery {
    /// A query with explicit node, edge, and depth bounds.
    #[allow(unknown_lints, usize_in_public_api)] // graph bounds mirror collection lengths
    pub fn new(
        root: mneme_core::RecordId,
        max_nodes: usize,
        max_edges: usize,
        max_depth: usize,
    ) -> Self {
        GraphQuery {
            root,
            max_nodes,
            max_edges,
            max_depth,
        }
    }
}

/// A canonical entity in the bounded graph, plus directly associated provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNode {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub label: String,
    pub depth: usize,
    pub properties: Vec<PropertyControl>,
    pub documents: Vec<mneme_core::RecordId>,
    pub assertions: Vec<mneme_core::RecordId>,
    pub evidence: Vec<mneme_core::RecordId>,
}

/// Available provenance for one canonical relation edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdgeProvenance {
    pub relation: mneme_core::RecordId,
    pub revision: mneme_core::RevisionId,
    pub recorded: mneme_core::RecordedTime,
    pub scope: mneme_core::ScopeId,
    pub relation_type: String,
    pub properties: mneme_core::Value,
    pub explanation: String,
}

/// One canonical relation edge between two included entity nodes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdge {
    pub projection: ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub from: mneme_core::RecordId,
    pub to: mneme_core::RecordId,
    pub provenance: GraphEdgeProvenance,
}

/// Explicit bounds and truncation evidence for a graph result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphCoverage {
    pub node_limit_reached: bool,
    pub edge_limit_reached: bool,
    pub depth_limit_reached: bool,
    pub ignored_non_entity_relations: usize,
}

/// One bounded graph result. Absence never establishes a negative relation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPage {
    pub metadata: ViewMetadata,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_depth: usize,
    pub coverage: GraphCoverage,
}

impl GraphPage {
    /// Human-readable coverage and an explicit non-existence disclaimer.
    pub fn coverage_label(&self) -> String {
        let mut reasons = Vec::new();
        if self.coverage.node_limit_reached {
            reasons.push("node limit reached");
        }
        if self.coverage.edge_limit_reached {
            reasons.push("edge limit reached");
        }
        if self.coverage.depth_limit_reached {
            reasons.push("depth limit reached");
        }
        if reasons.is_empty() {
            reasons.push("within declared limits");
        }
        if self.coverage.ignored_non_entity_relations > 0 {
            reasons.push("non-entity relations omitted");
        }
        format!(
            "{} nodes · {} edges · depth ≤ {} · node limit {} · edge limit {} · {} · omitted nodes/edges are not evidence of absence",
            self.nodes.len(),
            self.edges.len(),
            self.max_depth,
            self.max_nodes,
            self.max_edges,
            reasons.join(", ")
        )
    }
}

/// Bound on explanation nodes and exact excerpt bytes returned to the UI.
pub const INSPECTOR_MAX_NODES: usize = 32;
pub const INSPECTOR_MAX_EXCERPT_BYTES: usize = 2048;

/// One evidence item with its support relation, origin, and exact source state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimEvidence {
    pub evidence: mneme_core::RecordId,
    pub relation: String,
    pub origin: String,
    pub explanation: mneme_memory::EvidenceExplanation,
}

/// A claim/evidence inspection result. Forgotten or missing targets are
/// represented explicitly without fabricating claim or source content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimInspector {
    Available {
        metadata: ViewMetadata,
        explanation: Box<mneme_memory::Explanation>,
        evidence: Vec<ClaimEvidence>,
        /// Deduplicated source-revision roots across all inspected evidence.
        ancestry_roots: Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
    },
    Unavailable {
        metadata: ViewMetadata,
        target: mneme_core::RecordId,
        reason: String,
    },
}

impl ClaimInspector {
    pub fn metadata(&self) -> &ViewMetadata {
        match self {
            ClaimInspector::Available { metadata, .. }
            | ClaimInspector::Unavailable { metadata, .. } => metadata,
        }
    }

    pub fn claim(&self) -> Option<mneme_core::RecordId> {
        match self {
            ClaimInspector::Available { explanation, .. } => {
                Some(explanation.assertion.record.record_id)
            }
            ClaimInspector::Unavailable { .. } => None,
        }
    }
}

/// A discoverable checkpoint record in the authorized scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointSummary {
    pub checkpoint: mneme_core::RecordId,
    pub goal: String,
    pub state: String,
}

/// One checkpoint episode, categorized for a read-only resume context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointEpisode {
    pub record: mneme_core::RecordId,
    pub episode_type: String,
    pub actor: String,
    pub occurred: mneme_core::ValidTime,
    pub recorded: mneme_core::RecordedTime,
    pub summary: String,
    pub source: Option<mneme_core::RecordId>,
    pub related: Vec<mneme_core::RecordId>,
    pub verified: bool,
}

/// Read-only checkpoint context. It records what was planned, attempted,
/// observed, and verified; it never executes or resumes an external action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointInspection {
    pub metadata: ViewMetadata,
    pub checkpoint: mneme_core::RecordId,
    pub goal: String,
    pub state: String,
    pub note: Option<String>,
    pub checkpoint_revision: mneme_core::WorkspaceRevisionId,
    pub current_revision: mneme_core::WorkspaceRevisionId,
    pub revision_changed: bool,
    pub planned: Vec<CheckpointEpisode>,
    pub attempts: Vec<CheckpointEpisode>,
    pub observations: Vec<CheckpointEpisode>,
    pub outcomes: Vec<CheckpointEpisode>,
    pub other: Vec<CheckpointEpisode>,
    pub verified_outcomes: Vec<mneme_core::RecordId>,
    pub unresolved_attempts: Vec<mneme_core::RecordId>,
}

struct CheckpointEpisodeGroups {
    planned: Vec<CheckpointEpisode>,
    attempts: Vec<CheckpointEpisode>,
    observations: Vec<CheckpointEpisode>,
    outcomes: Vec<CheckpointEpisode>,
    other: Vec<CheckpointEpisode>,
    unresolved_attempts: Vec<mneme_core::RecordId>,
}

impl CheckpointInspection {
    /// Resume is deliberately read-only. This flag names the uncertainty for
    /// the UI; it is not an instruction to execute the next step.
    pub fn has_unresolved_attempts(&self) -> bool {
        !self.unresolved_attempts.is_empty()
    }
}

/// Number of superseded recall outcomes retained for audit/display.
pub const RECALL_SUPERSEDED_LIMIT: usize = 8;

/// One recall result with execution status kept separate from coverage.
#[derive(Clone, Debug)]
pub struct RecallOutcome {
    pub query_id: u64,
    pub query: String,
    pub status: mneme_recall::Execution,
    pub response: Option<mneme_recall::Response>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
struct ActiveRecall {
    query_id: u64,
    query: String,
    cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// UI-side recall operation slot. A response is accepted only for the currently
/// active query; superseded responses are retained with their own status.
#[derive(Clone, Debug, Default)]
pub struct RecallSession {
    next_id: u64,
    active: Option<ActiveRecall>,
    current: Option<RecallOutcome>,
    superseded: Vec<RecallOutcome>,
}

impl RecallSession {
    /// Construct an empty recall slot.
    pub fn new() -> Self {
        RecallSession {
            next_id: 0,
            active: None,
            current: None,
            superseded: Vec::new(),
        }
    }

    /// Start a new query, cancel any previous worker, and return its id/token.
    pub fn begin(
        &mut self,
        query: impl Into<String>,
    ) -> (u64, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        if let Some(active) = &self.active {
            active
                .cancellation
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(previous) = self.current.take() {
            self.superseded.push(previous);
            let excess = self
                .superseded
                .len()
                .saturating_sub(RECALL_SUPERSEDED_LIMIT);
            if excess > 0 {
                self.superseded.drain(0..excess);
            }
        }
        self.next_id = self.next_id.saturating_add(1);
        let query = query.into();
        let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.active = Some(ActiveRecall {
            query_id: self.next_id,
            query,
            cancellation: cancellation.clone(),
        });
        (self.next_id, cancellation)
    }

    /// Request cancellation of the active worker. The eventual response still
    /// carries its own cancelled/timeout status.
    pub fn cancel(&mut self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        active
            .cancellation
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let query_id = active.query_id;
        let query = active.query.clone();
        self.current = Some(RecallOutcome {
            query_id,
            query,
            status: mneme_recall::Execution::Cancelled,
            response: None,
            error: None,
        });
        true
    }

    /// Accept a response only when it belongs to the active query.
    pub fn finish(
        &mut self,
        query_id: u64,
        query: impl Into<String>,
        result: Result<mneme_recall::Response, UiError>,
    ) -> bool {
        let query = query.into();
        let outcome = match result {
            Ok(response) => RecallOutcome {
                query_id,
                query: query.clone(),
                status: response.status,
                response: Some(response),
                error: None,
            },
            Err(error) => RecallOutcome {
                query_id,
                query,
                status: mneme_recall::Execution::Failed,
                response: None,
                error: Some(error.to_string()),
            },
        };
        let is_accepted = self
            .active
            .as_ref()
            .is_some_and(|active| active.query_id == query_id);
        if is_accepted {
            self.active = None;
            self.current = Some(outcome);
        } else {
            self.superseded.push(outcome);
            let excess = self
                .superseded
                .len()
                .saturating_sub(RECALL_SUPERSEDED_LIMIT);
            if excess > 0 {
                self.superseded.drain(0..excess);
            }
        }
        is_accepted
    }

    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_query(&self) -> Option<(u64, &str)> {
        self.active
            .as_ref()
            .map(|active| (active.query_id, active.query.as_str()))
    }

    pub fn current(&self) -> Option<&RecallOutcome> {
        self.current.as_ref()
    }

    pub fn superseded(&self) -> &[RecallOutcome] {
        &self.superseded
    }
}

/// Cloneable recall runner for background UI tasks; it opens its own workspace.
#[derive(Clone)]
pub struct RecallRunner {
    workspace_root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    /// The process-wide verified-record facts every handle it opens shares.
    cache: mneme_store::SharedRecordCache,
}

impl std::fmt::Debug for RecallRunner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecallRunner")
            .field("workspace_root", &self.workspace_root)
            .field("actor", &self.actor)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

impl RecallRunner {
    pub fn recall(
        &self,
        query: &str,
        max_time_ms: u128,
        cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<mneme_recall::Response, UiError> {
        let mut workspace = open_workspace(&self.workspace_root, &self.cache)?;
        let revision = workspace.current_revision()?;
        let mut request = mneme_recall::Request::lexical(
            &self.actor,
            self.scope.clone(),
            revision,
            current_timestamp(),
            query,
        );
        request.max_time_ms = max_time_ms;
        request.cancellation = Some(cancellation);
        mneme_recall::Service::new(&mut workspace)
            .recall(request)
            .map_err(|error| UiError::State(error.to_string()))
    }
}

#[allow(unknown_lints, ambient_clock, fallible_int_fallback, sentinel_fallback)] // UI timestamp boundary
fn current_timestamp() -> mneme_core::Timestamp {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    mneme_core::Timestamp::from_nanos(nanos)
}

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
    ) -> Result<Self, UiError> {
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

#[derive(Debug, Default)]
struct DraftSession {
    owner: std::sync::Mutex<Option<DraftSessionOwner>>,
    // Cloned controllers share the latest durable identity, not a copy of its text.
    // Lock order is workspace generation guard, latest identity, then owner.
    latest: std::sync::Mutex<Option<drafts::DraftIdentity>>,
    next_version: std::sync::atomic::AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DraftWriteIntent {
    Edit,
    Recover,
}

#[derive(Debug)]
struct DraftSessionOwner {
    document: mneme_core::RecordId,
    id: String,
    directory: std::path::PathBuf,
    lock_path: std::path::PathBuf,
    _lock: std::fs::File,
}

impl Drop for DraftSession {
    fn drop(&mut self) {
        let Ok(owner) = self.owner.get_mut() else {
            return;
        };
        let Some(owner) = owner.as_ref() else {
            return;
        };
        let is_empty_except_lock =
            std::fs::read_dir(&owner.directory)
                .ok()
                .is_some_and(|mut entries| {
                    entries.all(|entry| {
                        entry.is_ok_and(|entry| entry.file_name() == drafts::DRAFT_OWNER_LOCK_FILE)
                    })
                });
        if !is_empty_except_lock {
            return;
        }
        if std::fs::remove_file(&owner.lock_path).is_ok()
            && std::fs::remove_dir(&owner.directory).is_ok()
            && let Some(parent) = owner.directory.parent()
        {
            #[allow(unknown_lints, ignored_result)]
            let _ = drafts::flush_directory(parent);
        }
    }
}

/// UI-owned draft persistence below the workspace's `.mneme-ui` directory.
///
/// Final and temporary artifacts are unique to one editing session and
/// version. The workspace retention participant inventories the complete
/// directory, including legacy document-only files and quarantines.
#[derive(Clone, Debug)]
pub struct DraftStore {
    workspace_root: std::path::PathBuf,
    root: std::path::PathBuf,
    session: std::sync::Arc<DraftSession>,
}

struct DraftDiscovery<'a> {
    root: &'a std::path::Path,
    document: mneme_core::RecordId,
    visited: usize,
    inventory: &'a mut DraftInventory,
}

impl DraftStore {
    /// Bind a draft store to one workspace root.
    pub fn new(workspace_root: impl AsRef<std::path::Path>) -> Self {
        let workspace_root = workspace_root
            .as_ref()
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.as_ref().to_path_buf());
        DraftStore {
            root: workspace_root.join(".mneme-ui").join("drafts"),
            workspace_root,
            session: std::sync::Arc::new(DraftSession::default()),
        }
    }

    /// The retained directory, relative to the workspace root.
    pub const INVENTORY_LOCATOR: &'static str = ".mneme-ui/drafts";

    /// The concrete root registered with the retention participant.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    fn legacy_path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(format!("{}.json", document.to_hex()))
    }

    fn legacy_temporary_path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(format!("{}.json.tmp", document.to_hex()))
    }

    fn legacy_quarantined_path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root
            .join(format!("{}.json.corrupt", document.to_hex()))
    }

    fn document_directory(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(document.to_hex())
    }

    fn session_directory(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
    ) -> std::path::PathBuf {
        self.document_directory(document).join(session_id)
    }

    fn session_artifact_path(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
        version: u64,
        artifact: DraftArtifact,
    ) -> std::path::PathBuf {
        let extension = match artifact {
            DraftArtifact::Final => "json",
            DraftArtifact::Temporary => "tmp",
            DraftArtifact::Quarantined => "corrupt",
        };
        self.session_directory(document, session_id)
            .join(format!("{version:020}.{extension}"))
    }

    /// Persist one new version owned by this editing session.
    ///
    /// The shared workspace lock is acquired and the eligibility generation is
    /// checked before creating any artifact. A unique temporary path is
    /// flushed before rename; a reader never removes it.
    pub fn save(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        draft: &Draft,
    ) -> Result<DraftCandidate, UiError> {
        self.persist(workspace, pinned_generation, draft, DraftWriteIntent::Edit)
    }

    fn persist(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        draft: &Draft,
        intent: DraftWriteIntent,
    ) -> Result<DraftCandidate, UiError> {
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut latest = self
            .session
            .latest
            .lock()
            .map_err(|_| UiError::State("draft version lock is poisoned".to_owned()))?;
        if intent == DraftWriteIntent::Recover && latest.is_some() {
            return Err(UiError::Conflict(
                "newer draft text exists; recovery was not applied".to_owned(),
            ));
        }
        let session_id = self.ensure_session(draft.document)?;
        let version = self.next_version()?;
        let directory = self
            .safe_directory(&self.session_directory(draft.document, &session_id), true)?
            .ok_or_else(|| UiError::State("draft session directory is unavailable".to_owned()))?;
        if self.session_entry_count(&directory)? >= drafts::MAX_DRAFT_SESSION_ENTRIES {
            return Err(UiError::State(
                "draft session contains too many interrupted versions".to_owned(),
            ));
        }
        let stored = drafts::StoredDraft {
            schema_version: Some(drafts::DRAFT_SCHEMA_VERSION),
            session_id: Some(session_id.clone()),
            version: Some(version),
            document: draft.document.to_hex(),
            path: draft.path.clone(),
            title: draft.title.clone(),
            base_revision: draft.base_revision.to_hex(),
            source: draft.source.clone(),
            idempotency_key: draft.idempotency_key.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&stored)?;
        if bytes.len() > drafts::MAX_DRAFT_FILE_BYTES {
            return Err(UiError::State(
                "draft artifact exceeds its size bound".to_owned(),
            ));
        }
        let temp = directory.join(format!("{version:020}.tmp"));
        let path = directory.join(format!("{version:020}.json"));
        write_flushed(&temp, &bytes)?;
        if let Err(error) = std::fs::rename(&temp, &path) {
            // This exact temporary file belongs to this failed save; no reader
            // or other session may remove it.
            #[allow(unknown_lints, ignored_result)]
            let _ = std::fs::remove_file(&temp);
            return Err(io_error(error));
        }
        drafts::flush_directory(&directory)?;
        let candidate = DraftCandidate {
            draft: draft.clone(),
            session_id: Some(session_id),
            version,
            artifact: DraftArtifact::Final,
            identity: drafts::DraftIdentity {
                path,
                digest: mneme_core::ContentDigest::of_source_bytes(&bytes),
            },
        };
        if let Some(previous) = latest.as_ref() {
            self.remove_identity(previous)?;
        }
        *latest = Some(candidate.identity.clone());
        Ok(candidate)
    }

    /// Discover every readable version without mutating or unlinking artifacts.
    pub fn discover(&self, document: mneme_core::RecordId) -> DraftInventory {
        let mut inventory = DraftInventory::default();
        let Some(root) = self.inventory_root(&mut inventory) else {
            return inventory;
        };
        self.discover_legacy_artifacts(&root, document, &mut inventory);
        let directory = self.document_directory(document);
        let Some(directory) = self.inventory_directory(&root, &directory, &mut inventory) else {
            return inventory;
        };
        let mut discovery = DraftDiscovery {
            root: &root,
            document,
            visited: 0,
            inventory: &mut inventory,
        };
        self.discover_sessions(&directory, &mut discovery);
        inventory.candidates.sort_by(|left, right| {
            left.session_id
                .cmp(&right.session_id)
                .then(left.version.cmp(&right.version))
                .then(left.artifact.cmp(&right.artifact))
        });
        inventory
    }

    fn discover_legacy_artifacts(
        &self,
        root: &std::path::Path,
        document: mneme_core::RecordId,
        inventory: &mut DraftInventory,
    ) {
        for artifact in [
            DraftArtifact::Final,
            DraftArtifact::Temporary,
            DraftArtifact::Quarantined,
        ] {
            let path = match artifact {
                DraftArtifact::Final => self.legacy_path(document),
                DraftArtifact::Temporary => self.legacy_temporary_path(document),
                DraftArtifact::Quarantined => self.legacy_quarantined_path(document),
            };
            self.discover_file(
                root,
                drafts::DraftLocation {
                    document,
                    session_id: None,
                    version: 0,
                    artifact,
                    path: &path,
                },
                inventory,
            );
        }
    }

    fn discover_sessions(&self, directory: &std::path::Path, discovery: &mut DraftDiscovery<'_>) {
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "draft session inventory could not read {}: {error}",
                    directory.display(),
                ));
                return;
            }
        };
        for entry in entries {
            discovery.visited += 1;
            if discovery.visited > drafts::MAX_DRAFT_INVENTORY_ENTRIES {
                discovery.inventory.complete = false;
                discovery
                    .inventory
                    .diagnostics
                    .push("draft session inventory exceeds its entry bound".to_owned());
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    discovery.inventory.complete = false;
                    discovery
                        .inventory
                        .diagnostics
                        .push(format!("draft session entry is inaccessible: {error}"));
                    continue;
                }
            };
            let session_id = entry.file_name().to_string_lossy().into_owned();
            if !drafts::is_session_id(&session_id) {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "unknown draft session entry {}",
                    entry.path().display()
                ));
                continue;
            }
            let session_directory = entry.path();
            let Some(session_directory) =
                self.inventory_directory(discovery.root, &session_directory, discovery.inventory)
            else {
                continue;
            };
            self.discover_session_artifacts(&session_directory, &session_id, discovery);
        }
    }

    fn discover_session_artifacts(
        &self,
        directory: &std::path::Path,
        session_id: &str,
        discovery: &mut DraftDiscovery<'_>,
    ) {
        let session_entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) => {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "draft session {} is inaccessible: {error}",
                    directory.display()
                ));
                return;
            }
        };
        for session_entry in session_entries {
            discovery.visited += 1;
            if discovery.visited > drafts::MAX_DRAFT_INVENTORY_ENTRIES {
                discovery.inventory.complete = false;
                discovery
                    .inventory
                    .diagnostics
                    .push("draft inventory exceeds its entry bound".to_owned());
                break;
            }
            let session_entry = match session_entry {
                Ok(entry) => entry,
                Err(error) => {
                    discovery.inventory.complete = false;
                    discovery
                        .inventory
                        .diagnostics
                        .push(format!("draft artifact is inaccessible: {error}"));
                    continue;
                }
            };
            let name = session_entry.file_name().to_string_lossy().into_owned();
            if name == drafts::DRAFT_OWNER_LOCK_FILE {
                match std::fs::symlink_metadata(session_entry.path()) {
                    Ok(metadata)
                        if metadata.is_file()
                            && !metadata.file_type().is_symlink()
                            && metadata.len() == 0 => {}
                    _ => {
                        discovery.inventory.complete = false;
                        discovery.inventory.diagnostics.push(format!(
                            "draft session owner lock is inaccessible or malformed: {}",
                            session_entry.path().display()
                        ));
                    }
                }
                continue;
            }
            let Some((version, artifact)) = drafts::parse_session_artifact(&name) else {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "unknown draft artifact {}",
                    session_entry.path().display()
                ));
                continue;
            };
            self.discover_file(
                discovery.root,
                drafts::DraftLocation {
                    document: discovery.document,
                    session_id: Some(session_id),
                    version,
                    artifact,
                    path: &session_entry.path(),
                },
                discovery.inventory,
            );
        }
    }

    /// Load one unambiguous draft. Multiple sessions require explicit recovery.
    pub fn load(&self, document: mneme_core::RecordId) -> Result<Option<Draft>, UiError> {
        self.load_reporting(document)
            .map(|(draft, _diagnostic)| draft)
    }

    /// Inspect draft artifacts without mutating or unlinking any candidate.
    pub fn load_reporting(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<(Option<Draft>, Option<String>), UiError> {
        let inventory = self.discover(document);
        let diagnostic = inventory.diagnostics.first().cloned();
        if !inventory.complete {
            return Ok((
                None,
                diagnostic.or_else(|| {
                    Some("draft inventory is incomplete; no draft was recovered".to_owned())
                }),
            ));
        }
        if inventory.candidates.len() == 1 {
            return Ok((
                inventory
                    .candidates
                    .first()
                    .map(|candidate| candidate.draft.clone()),
                diagnostic,
            ));
        }
        if inventory.candidates.len() > 1 {
            return Ok((
                None,
                Some("multiple independent drafts are available for explicit recovery".to_owned()),
            ));
        }
        Ok((None, diagnostic))
    }

    /// Re-read and authenticate a candidate before making a recovery copy.
    pub fn read_candidate(&self, candidate: &DraftCandidate) -> Result<Draft, UiError> {
        let bytes = self.read_candidate_bytes(candidate)?;
        if mneme_core::ContentDigest::of_source_bytes(&bytes) != candidate.identity.digest {
            return Err(UiError::Conflict(
                "draft changed after it was discovered; recover the current version".to_owned(),
            ));
        }
        drafts::decode_stored_draft(
            &bytes,
            candidate.draft.document,
            candidate.session_id.as_deref(),
            candidate.version,
        )
        .map_err(UiError::State)
    }

    /// Remove only the exact bytes and version represented by `candidate`.
    pub fn remove(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        candidate: &DraftCandidate,
    ) -> Result<bool, UiError> {
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut latest = self
            .session
            .latest
            .lock()
            .map_err(|_| UiError::State("draft version lock is poisoned".to_owned()))?;
        let is_removed = self.remove_identity(&candidate.identity)?;
        if latest.as_ref() == Some(&candidate.identity) && is_removed {
            *latest = None;
        }
        Ok(is_removed)
    }

    fn remove_identity(&self, identity: &drafts::DraftIdentity) -> Result<bool, UiError> {
        let Some(root) = self.safe_directory(&self.root, false)? else {
            return Ok(false);
        };
        let Some(bytes) = self.read_optional_bytes(&root, &identity.path)? else {
            return Ok(false);
        };
        if mneme_core::ContentDigest::of_source_bytes(&bytes) != identity.digest {
            return Ok(false);
        }
        let metadata = std::fs::symlink_metadata(&identity.path).map_err(io_error)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Ok(false);
        }
        std::fs::remove_file(&identity.path).map_err(io_error)?;
        if let Some(parent) = identity.path.parent() {
            drafts::flush_directory(parent)?;
        }
        Ok(true)
    }

    fn recover_for_open(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        document: mneme_core::RecordId,
    ) -> Result<RecoveredDrafts, UiError> {
        let mut diagnostics = self.prepare_legacy(workspace, generation, document)?;
        let inventory = {
            let _guard = workspace.eligibility_guard(generation)?;
            self.discover(document)
        };
        diagnostics.extend(inventory.diagnostics.clone());
        let (draft, identity) = if inventory.complete
            && inventory.candidates.len() == 1
            && inventory.candidates[0].artifact == DraftArtifact::Final
        {
            let candidate = &inventory.candidates[0];
            let draft = candidate.draft.clone();
            let identity = if self.adopt_candidate(workspace, generation, candidate)? {
                candidate.clone()
            } else {
                self.save(workspace, generation, &draft)?
            };
            (Some(draft), Some(identity))
        } else {
            (None, None)
        };
        if inventory.candidates.len() > 1 {
            diagnostics
                .push("multiple independent drafts are available for explicit recovery".to_owned());
        } else if inventory.candidates.len() == 1
            && inventory.candidates[0].artifact != DraftArtifact::Final
        {
            diagnostics.push(
                "an interrupted or quarantined draft is available for explicit recovery".to_owned(),
            );
        }
        if !inventory.complete {
            diagnostics.push("draft inventory is incomplete; no draft was recovered".to_owned());
        }
        Ok(RecoveredDrafts {
            draft,
            identity,
            inventory_complete: inventory.complete,
            candidate_count: inventory.candidates.len(),
            diagnostics,
        })
    }

    /// Migrate legacy final files byte-for-byte and quarantine malformed finals.
    /// The caller's generation guard is held before any rename occurs.
    fn prepare_legacy(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        document: mneme_core::RecordId,
    ) -> Result<Vec<String>, UiError> {
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut diagnostics = Vec::new();
        let root = match self.safe_directory(&self.root, false) {
            Ok(Some(root)) => root,
            Ok(None) => return Ok(diagnostics),
            Err(error) => {
                diagnostics.push(format!("legacy draft inventory is unavailable: {error}"));
                return Ok(diagnostics);
            }
        };
        let legacy = self.legacy_path(document);
        let legacy_bytes = match self.read_optional_bytes(&root, &legacy) {
            Ok(bytes) => bytes,
            Err(error) => {
                diagnostics.push(format!("legacy draft could not be inspected: {error}"));
                return Ok(diagnostics);
            }
        };
        if let Some(bytes) = legacy_bytes {
            if drafts::decode_stored_draft(&bytes, document, None, 0).is_ok() {
                let session_id = self.ensure_session(document)?;
                let version = self.next_version()?;
                let directory = self
                    .safe_directory(&self.session_directory(document, &session_id), true)?
                    .ok_or_else(|| {
                        UiError::State("draft session directory is unavailable".to_owned())
                    })?;
                let destination = self.session_artifact_path(
                    document,
                    &session_id,
                    version,
                    DraftArtifact::Final,
                );
                match std::fs::rename(&legacy, &destination) {
                    Ok(()) => {
                        drafts::flush_directory(&directory)?;
                        drafts::flush_directory(&root)?;
                    }
                    Err(error) => diagnostics
                        .push(format!("legacy draft migration was not completed: {error}")),
                }
            } else if let Some(diagnostic) =
                self.quarantine_legacy_final(&root, &legacy, document)?
            {
                diagnostics.push(diagnostic);
            }
        }
        diagnostics.extend(self.quarantine_corrupt_session_finals(document, &root));
        Ok(diagnostics)
    }

    fn quarantine_legacy_final(
        &self,
        root: &std::path::Path,
        legacy: &std::path::Path,
        document: mneme_core::RecordId,
    ) -> Result<Option<String>, UiError> {
        let quarantined = self.legacy_quarantined_path(document);
        let diagnostic = match std::fs::symlink_metadata(&quarantined) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = std::fs::rename(legacy, &quarantined) {
                    format!("malformed legacy draft could not be quarantined: {error}")
                } else {
                    drafts::flush_directory(root)?;
                    "a saved draft was unreadable and has been quarantined; the committed source is unchanged"
                        .to_owned()
                }
            }
            Ok(_) => {
                "malformed legacy draft remains because its quarantine path is occupied".to_owned()
            }
            Err(error) => {
                format!("malformed legacy draft quarantine path is inaccessible: {error}")
            }
        };
        Ok(Some(diagnostic))
    }

    fn quarantine_corrupt_session_finals(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
    ) -> Vec<String> {
        let mut diagnostics = Vec::with_capacity(drafts::MAX_DRAFT_SESSION_ENTRIES);
        let Some(document_directory) = self.inventory_directory(
            root,
            &self.document_directory(document),
            &mut DraftInventory::default(),
        ) else {
            return diagnostics;
        };
        let sessions = match std::fs::read_dir(&document_directory) {
            Ok(sessions) => sessions,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return diagnostics,
            Err(error) => {
                diagnostics.push(format!("draft sessions could not be inspected: {error}"));
                return diagnostics;
            }
        };
        for session in sessions {
            let session = match session {
                Ok(session) => session,
                Err(error) => {
                    diagnostics.push(format!("draft session entry is inaccessible: {error}"));
                    continue;
                }
            };
            let session_id = session.file_name().to_string_lossy().into_owned();
            if !drafts::is_session_id(&session_id) {
                continue;
            }
            let Some(session_directory) =
                self.inventory_directory(root, &session.path(), &mut DraftInventory::default())
            else {
                continue;
            };
            self.quarantine_session_finals(
                document,
                root,
                &session_directory,
                &session_id,
                &mut diagnostics,
            );
        }
        diagnostics
    }

    fn quarantine_session_finals(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
        session_directory: &std::path::Path,
        session_id: &str,
        diagnostics: &mut Vec<String>,
    ) {
        diagnostics.reserve(drafts::MAX_DRAFT_SESSION_ENTRIES);
        let files = match std::fs::read_dir(session_directory) {
            Ok(files) => files,
            Err(error) => {
                diagnostics.push(format!("draft session is inaccessible: {error}"));
                return;
            }
        };
        for file in files {
            let file = match file {
                Ok(file) => file,
                Err(error) => {
                    diagnostics.push(format!("draft artifact is inaccessible: {error}"));
                    continue;
                }
            };
            let name = file.file_name().to_string_lossy().into_owned();
            let Some((version, DraftArtifact::Final)) = drafts::parse_session_artifact(&name)
            else {
                continue;
            };
            let path = file.path();
            self.quarantine_session_final(
                root,
                session_directory,
                drafts::DraftLocation {
                    document,
                    session_id: Some(session_id),
                    version,
                    artifact: DraftArtifact::Final,
                    path: &path,
                },
                diagnostics,
            );
        }
    }

    fn quarantine_session_final(
        &self,
        root: &std::path::Path,
        session_directory: &std::path::Path,
        location: drafts::DraftLocation<'_>,
        diagnostics: &mut Vec<String>,
    ) {
        let bytes = match self.read_optional_bytes(root, location.path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return,
            Err(error) => {
                diagnostics.push(format!("draft final could not be inspected: {error}"));
                return;
            }
        };
        if drafts::decode_stored_draft(
            &bytes,
            location.document,
            location.session_id,
            location.version,
        )
        .is_ok()
        {
            return;
        }
        let Some(session_id) = location.session_id else {
            return;
        };
        let quarantine = self.session_artifact_path(
            location.document,
            session_id,
            location.version,
            DraftArtifact::Quarantined,
        );
        match std::fs::symlink_metadata(&quarantine) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = std::fs::rename(location.path, &quarantine) {
                    diagnostics.push(format!(
                        "malformed session draft could not be quarantined: {error}"
                    ));
                } else {
                    if let Err(error) = drafts::flush_directory(session_directory) {
                        diagnostics.push(format!(
                            "session quarantine directory flush failed: {error}"
                        ));
                    }
                    diagnostics.push(
                        "a saved session draft was unreadable and has been quarantined".to_owned(),
                    );
                }
            }
            Ok(_) => diagnostics.push(
                "malformed session draft remains because its quarantine path is occupied"
                    .to_owned(),
            ),
            Err(error) => {
                diagnostics.push(format!("session quarantine path is inaccessible: {error}"))
            }
        }
    }

    fn inventory_root(&self, inventory: &mut DraftInventory) -> Option<std::path::PathBuf> {
        match self.safe_directory(&self.root, false) {
            Ok(root) => root,
            Err(error) => {
                inventory.complete = false;
                inventory
                    .diagnostics
                    .push(format!("draft inventory is unavailable: {error}"));
                None
            }
        }
    }

    fn inventory_directory(
        &self,
        root: &std::path::Path,
        path: &std::path::Path,
        inventory: &mut DraftInventory,
    ) -> Option<std::path::PathBuf> {
        if !path.starts_with(&self.root) {
            inventory.complete = false;
            inventory
                .diagnostics
                .push("draft path escapes its registered participant".to_owned());
            return None;
        }
        match self.safe_directory(path, false) {
            Ok(directory) => directory,
            Err(error) => {
                inventory.complete = false;
                inventory.diagnostics.push(format!(
                    "draft inventory cannot inspect {}: {error}",
                    path.display()
                ));
                None
            }
        }
        .filter(|directory| directory.starts_with(root))
    }

    fn discover_file(
        &self,
        root: &std::path::Path,
        location: drafts::DraftLocation<'_>,
        inventory: &mut DraftInventory,
    ) {
        let drafts::DraftLocation {
            document,
            session_id,
            version,
            artifact,
            path,
        } = location;
        if !path.starts_with(root) {
            inventory.complete = false;
            inventory
                .diagnostics
                .push("draft artifact escapes its registered participant".to_owned());
            return;
        }
        let bytes = match self.read_optional_bytes(root, path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return,
            Err(error) => {
                inventory.complete = false;
                inventory.diagnostics.push(format!(
                    "draft artifact {} is inaccessible: {error}",
                    path.display()
                ));
                return;
            }
        };
        match drafts::decode_stored_draft(&bytes, document, session_id, version) {
            Ok(draft) => inventory.candidates.push(DraftCandidate {
                draft,
                session_id: session_id.map(str::to_owned),
                version,
                artifact,
                identity: drafts::DraftIdentity {
                    path: path.to_path_buf(),
                    digest: mneme_core::ContentDigest::of_source_bytes(&bytes),
                },
            }),
            Err(error) => inventory.diagnostics.push(format!(
                "draft artifact {} is not recoverable: {error}",
                path.display()
            )),
        }
    }

    fn read_candidate_bytes(&self, candidate: &DraftCandidate) -> Result<Vec<u8>, UiError> {
        let root = self
            .safe_directory(&self.root, false)?
            .ok_or_else(|| UiError::Io("draft directory is absent".to_owned()))?;
        if !candidate.identity.path.starts_with(&root) {
            return Err(UiError::State(
                "draft candidate escapes its registered participant".to_owned(),
            ));
        }
        self.read_optional_bytes(&root, &candidate.identity.path)?
            .ok_or_else(|| UiError::Io("draft candidate is absent".to_owned()))
    }

    fn read_optional_bytes(
        &self,
        root: &std::path::Path,
        path: &std::path::Path,
    ) -> Result<Option<Vec<u8>>, UiError> {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(error)),
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(UiError::State(
                "draft artifact is not a regular file".to_owned(),
            ));
        }
        let canonical = path.canonicalize().map_err(io_error)?;
        if !canonical.starts_with(root) {
            return Err(UiError::State(
                "draft artifact escapes its participant".to_owned(),
            ));
        }
        use std::io::Read as _;
        let file = std::fs::File::open(path).map_err(io_error)?;
        let mut bytes = Vec::new();
        file.take((drafts::MAX_DRAFT_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() > drafts::MAX_DRAFT_FILE_BYTES {
            return Err(UiError::State(
                "draft artifact exceeds its size bound".to_owned(),
            ));
        }
        Ok(Some(bytes))
    }

    fn safe_directory(
        &self,
        path: &std::path::Path,
        create: bool,
    ) -> Result<Option<std::path::PathBuf>, UiError> {
        let workspace = self.workspace_root.canonicalize().map_err(io_error)?;
        let relative = path
            .strip_prefix(&self.workspace_root)
            .map_err(|_| UiError::State("draft path escapes the workspace".to_owned()))?;
        let mut current = workspace.clone();
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return Err(UiError::State("draft path is not canonical".to_owned()));
            };
            current.push(name);
            match std::fs::symlink_metadata(&current) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(UiError::State("draft directory path is unsafe".to_owned()));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                    match std::fs::create_dir(&current) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(io_error(error)),
                    }
                    let metadata = std::fs::symlink_metadata(&current).map_err(io_error)?;
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(UiError::State("draft directory path is unsafe".to_owned()));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(io_error(error)),
            }
        }
        let canonical = current.canonicalize().map_err(io_error)?;
        if !canonical.starts_with(&workspace) {
            return Err(UiError::State(
                "draft directory escapes the workspace".to_owned(),
            ));
        }
        Ok(Some(canonical))
    }

    fn ensure_session(&self, document: mneme_core::RecordId) -> Result<String, UiError> {
        let mut owner = self
            .session
            .owner
            .lock()
            .map_err(|_| UiError::State("draft session lock is poisoned".to_owned()))?;
        if let Some(owner) = owner.as_ref() {
            if owner.document != document {
                return Err(UiError::State(
                    "draft store session belongs to another document".to_owned(),
                ));
            }
            self.safe_directory(&owner.directory, true)?;
            return Ok(owner.id.clone());
        }
        self.safe_directory(&self.document_directory(document), true)?
            .ok_or_else(|| UiError::State("draft document directory is unavailable".to_owned()))?;
        for _ in 0..16 {
            let session_id = mneme_store::payload::random_hex(16)
                .map_err(|error| UiError::Io(error.to_string()))?;
            let directory = self.session_directory(document, &session_id);
            match std::fs::create_dir(&directory) {
                Ok(()) => {
                    let directory = self.safe_directory(&directory, false)?.ok_or_else(|| {
                        UiError::State("draft session directory is unavailable".to_owned())
                    })?;
                    let lock_path = directory.join(drafts::DRAFT_OWNER_LOCK_FILE);
                    let lock = std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .create_new(true)
                        .open(&lock_path)
                        .map_err(io_error)?;
                    lock.lock().map_err(io_error)?;
                    drafts::flush_directory(&directory)?;
                    drafts::flush_directory(directory.parent().ok_or_else(|| {
                        UiError::State("draft document directory has no parent".to_owned())
                    })?)?;
                    *owner = Some(DraftSessionOwner {
                        document,
                        id: session_id.clone(),
                        directory,
                        lock_path,
                        _lock: lock,
                    });
                    return Ok(session_id);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(io_error(error)),
            }
        }
        Err(UiError::State(
            "could not allocate a unique draft session".to_owned(),
        ))
    }

    fn next_version(&self) -> Result<u64, UiError> {
        self.session
            .next_version
            .try_update(
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
                |version| version.checked_add(1),
            )
            .map(|version| version + 1)
            .map_err(|_| UiError::State("draft version space is exhausted".to_owned()))
    }

    fn adopt_candidate(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        candidate: &DraftCandidate,
    ) -> Result<bool, UiError> {
        let Some(session_id) = candidate.session_id.as_deref() else {
            return Ok(false);
        };
        if !drafts::is_session_id(session_id) {
            return Err(UiError::State(
                "draft session identity is malformed".to_owned(),
            ));
        }
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut current = self
            .session
            .latest
            .lock()
            .map_err(|_| UiError::State("draft version lock is poisoned".to_owned()))?;
        let mut owner = self
            .session
            .owner
            .lock()
            .map_err(|_| UiError::State("draft session lock is poisoned".to_owned()))?;
        if let Some(owner) = owner.as_ref() {
            if owner.document != candidate.draft.document || owner.id != session_id {
                return Ok(false);
            }
            if current
                .as_ref()
                .is_some_and(|identity| identity != &candidate.identity)
            {
                return Err(UiError::Conflict(
                    "newer draft text exists; recovery was not applied".to_owned(),
                ));
            }
            *current = Some(candidate.identity.clone());
            return Ok(true);
        }
        let directory = self
            .safe_directory(
                &self.session_directory(candidate.draft.document, session_id),
                false,
            )?
            .ok_or_else(|| UiError::Io("draft session directory is absent".to_owned()))?;
        let lock_path = directory.join(drafts::DRAFT_OWNER_LOCK_FILE);
        let lock = open_owner_lock(&lock_path)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok(false),
            Err(std::fs::TryLockError::Error(error)) => return Err(io_error(error)),
        }
        drafts::flush_directory(&directory)?;
        let mut latest = candidate.version;
        for entry in std::fs::read_dir(&directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some((version, _)) = drafts::parse_session_artifact(&name) {
                latest = latest.max(version);
            }
        }
        self.session
            .next_version
            .store(latest, std::sync::atomic::Ordering::Relaxed);
        *owner = Some(DraftSessionOwner {
            document: candidate.draft.document,
            id: session_id.to_owned(),
            directory,
            lock_path,
            _lock: lock,
        });
        *current = Some(candidate.identity.clone());
        Ok(true)
    }

    fn session_entry_count(&self, directory: &std::path::Path) -> Result<usize, UiError> {
        let mut count = 0_usize;
        for entry in std::fs::read_dir(directory).map_err(io_error)? {
            let _entry = entry.map_err(io_error)?;
            count += 1;
            if count >= drafts::MAX_DRAFT_SESSION_ENTRIES {
                break;
            }
        }
        Ok(count)
    }

    fn owns(&self, candidate: &DraftCandidate) -> bool {
        let Ok(owner) = self.session.owner.lock() else {
            return false;
        };
        owner.as_ref().is_some_and(|owner| {
            candidate.draft.document == owner.document
                && candidate.session_id.as_deref() == Some(owner.id.as_str())
        })
    }
}

fn write_flushed(path: &std::path::Path, bytes: &[u8]) -> Result<(), UiError> {
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)?;
    file.sync_all().map_err(io_error)
}

fn open_owner_lock(path: &std::path::Path) -> Result<std::fs::File, UiError> {
    let parent = path
        .parent()
        .ok_or_else(|| UiError::State("draft session lock has no parent".to_owned()))?;
    for _ in 0..2 {
        match std::fs::symlink_metadata(path) {
            Ok(metadata)
                if metadata.file_type().is_symlink()
                    || !metadata.is_file()
                    || metadata.len() != 0 =>
            {
                return Err(UiError::State("draft session lock is unsafe".to_owned()));
            }
            Ok(_) => {
                let file = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(path)
                    .map_err(io_error)?;
                let metadata = file.metadata().map_err(io_error)?;
                let canonical_parent = parent.canonicalize().map_err(io_error)?;
                let canonical_path = path.canonicalize().map_err(io_error)?;
                if !metadata.is_file()
                    || metadata.len() != 0
                    || canonical_path.parent() != Some(canonical_parent.as_path())
                {
                    return Err(UiError::State(
                        "draft session lock escapes its directory".to_owned(),
                    ));
                }
                return Ok(file);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(path)
                {
                    Ok(file) => return Ok(file),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(io_error(error)),
                }
            }
            Err(error) => return Err(io_error(error)),
        }
    }
    Err(UiError::State(
        "draft session lock changed during inspection".to_owned(),
    ))
}

/// The current canonical document and its projection identity.
#[derive(Clone, Debug)]
pub struct DocumentState {
    pub document: mneme_core::RecordId,
    pub path: String,
    pub title: String,
    pub entity: Option<mneme_core::RecordId>,
    pub source: String,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub scope: mneme_core::ScopeId,
    pub schema_version: u32,
    pub rule_version: String,
    pub index_version: String,
    /// Current panel cache. It is populated only for the metadata above.
    pub cached_rows: Vec<ProjectedEntity>,
    /// Bounded, plain-text source snippets for the shared view cache.
    pub cached_snippets: Vec<String>,
    /// Set when current access or erasure policy prevents redisplay.
    pub unavailable: Option<String>,
    pub draft: Option<Draft>,
    pub diagnostics: Vec<String>,
    pub status: String,
    pub publication: String,
    /// Startup recovery failure, when the workspace could not be recovered.
    ///
    /// Recovery runs whenever the controller opens a workspace. A failure is
    /// reported here and never aborts read-only startup.
    pub recovery: Option<String>,
}

impl DocumentState {
    /// Whether the recoverable draft is based on an earlier revision.
    ///
    /// A draft in this state can only be committed after a rebase, so the shell
    /// offers rebase, discard, and save-as-conflict-copy instead of a save that
    /// would fail.
    pub fn draft_base_is_behind(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.base_revision != self.revision)
    }
}

/// Result of a UI save or property edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiOutcome {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub status: String,
    pub publication: String,
}

/// A typed interaction translated by the application adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiIntent {
    SaveDraft,
    /// Drop the recoverable draft and keep the committed source.
    DiscardDraft,
    /// Move the draft's base onto the current committed revision.
    RebaseDraft,
    Refresh,
    EditProperty {
        selection: Selection,
        name: String,
        value: mneme_core::Value,
    },
    ChangeBinding {
        selection: Selection,
        entity: Option<mneme_core::RecordId>,
    },
}

/// Errors exposed to the UI, with no unauthorized detail.
#[derive(Debug)]
pub enum UiError {
    Store(mneme_store::Failure),
    Engine(mneme_memory::EvidenceError),
    Document(mneme_doc::DocumentError),
    State(String),
    Conflict(String),
    Denied,
    Io(String),
    Json(String),
}

impl std::fmt::Display for UiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UiError::Store(error) => write!(formatter, "workspace: {error}"),
            UiError::Engine(error) => write!(formatter, "memory: {error}"),
            UiError::Document(error) => write!(formatter, "document: {error}"),
            UiError::State(message) => write!(formatter, "UI state: {message}"),
            UiError::Conflict(message) => write!(formatter, "conflict: {message}"),
            UiError::Denied => write!(formatter, "operation is not authorized"),
            UiError::Io(message) => write!(formatter, "I/O: {message}"),
            UiError::Json(message) => write!(formatter, "draft JSON: {message}"),
        }
    }
}

impl std::error::Error for UiError {}

impl From<mneme_store::Failure> for UiError {
    fn from(error: mneme_store::Failure) -> Self {
        UiError::Store(error)
    }
}
impl From<mneme_memory::EvidenceError> for UiError {
    fn from(error: mneme_memory::EvidenceError) -> Self {
        UiError::Engine(error)
    }
}
impl From<mneme_doc::DocumentError> for UiError {
    fn from(error: mneme_doc::DocumentError) -> Self {
        UiError::Document(error)
    }
}
impl From<serde_json::Error> for UiError {
    fn from(error: serde_json::Error) -> Self {
        UiError::Json(error.to_string())
    }
}

fn io_error(error: std::io::Error) -> UiError {
    UiError::Io(error.to_string())
}

/// Draft state recovered before constructing its document controller.
struct RecoveredDrafts {
    draft: Option<Draft>,
    identity: Option<DraftCandidate>,
    inventory_complete: bool,
    candidate_count: usize,
    diagnostics: Vec<String>,
}

impl RecoveredDrafts {
    fn status(&self) -> &'static str {
        if self.identity.is_some() {
            "draft"
        } else if !self.inventory_complete {
            "draft inventory incomplete"
        } else if self.candidate_count > 1 {
            "multiple drafts available"
        } else if !self.diagnostics.is_empty() {
            "draft recovery required"
        } else {
            "ready"
        }
    }
}

/// Owned inputs for opening one document controller.
struct ControllerOpen {
    root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    document: mneme_core::RecordId,
    clock: std::sync::Arc<dyn mneme_store::Clock>,
    faults: std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: mneme_store::SharedRecordCache,
}

impl ControllerOpen {
    /// Process-default clock and fault injector with an explicit cache.
    fn with_defaults(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        ControllerOpen {
            root: root.as_ref().to_path_buf(),
            actor: actor.into(),
            scope,
            document,
            clock: std::sync::Arc::new(mneme_store::SystemClock),
            faults: std::sync::Arc::new(mneme_store::NoFaults),
            cache,
        }
    }

    /// An explicit workspace configuration with a fresh cache.
    fn from_config(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        config: mneme_store::WorkspaceConfig,
    ) -> Self {
        ControllerOpen {
            root: root.as_ref().to_path_buf(),
            actor: actor.into(),
            scope,
            document,
            clock: std::sync::Arc::from(config.clock),
            faults: std::sync::Arc::from(config.faults),
            cache: mneme_store::SharedRecordCache::new(),
        }
    }
}

/// A local application controller over one workspace and one document.
///
/// The clone is a detached copy of the same data: it shares no live connection
/// and no mutable state, so a command or a read can run on it off the UI thread.
#[derive(Clone)]
pub struct WorkspaceController {
    workspace_root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    document: mneme_core::RecordId,
    /// The clock every handle this controller opens shares with the ledger.
    clock: std::sync::Arc<dyn mneme_store::Clock>,
    /// The fault injector every handle shares, so a test-injected fault is
    /// observed by every operation instead of only the first read.
    faults: std::sync::Arc<dyn mneme_store::FaultInjector>,
    /// Verified-record facts every handle this controller opens shares, so a
    /// controller reopened on the same root does not verify the whole
    /// workspace again (DesktopAudit-10).
    cache: mneme_store::SharedRecordCache,
    state: DocumentState,
    drafts: DraftStore,
    /// The exact durable session/version this controller currently owns.
    draft_identity: Option<DraftCandidate>,
    /// Responses that were lost after their command had already committed.
    recovered_saves: Vec<String>,
}

impl WorkspaceController {
    /// Open a document projection and any recoverable draft.
    pub fn open(
        workspace_root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
    ) -> Result<Self, UiError> {
        Self::open_with_config(
            workspace_root,
            actor,
            scope,
            document,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
    }

    /// Open a document projection that shares `cache` with every handle it
    /// opens, including the read this call performs.
    pub fn open_shared(
        workspace_root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        cache: mneme_store::SharedRecordCache,
    ) -> Result<Self, UiError> {
        Self::open_from(ControllerOpen::with_defaults(
            workspace_root,
            actor,
            scope,
            document,
            cache,
        ))
    }

    /// Open the controller against an explicitly configured workspace.
    ///
    /// The desktop application uses the default configuration. Tests use this
    /// entry point to exercise commit/publication recovery boundaries.
    pub fn open_with_config(
        workspace_root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        config: mneme_store::WorkspaceConfig,
    ) -> Result<Self, UiError> {
        Self::open_from(ControllerOpen::from_config(
            workspace_root,
            actor,
            scope,
            document,
            config,
        ))
    }

    fn open_from(request: ControllerOpen) -> Result<Self, UiError> {
        let ControllerOpen {
            root,
            actor,
            scope,
            document,
            clock,
            faults,
            cache,
        } = request;
        let mut workspace = open_workspace_with(&root, &clock, &faults, &cache)?;
        let recovery = recover_workspace(&mut workspace);
        let loaded = load_document(&mut workspace, document, &scope)?;
        let drafts = DraftStore::new(&root);
        let draft_recovery = drafts.recover_for_open(&workspace, loaded.generation, document)?;
        let draft_status = draft_recovery.status().to_owned();
        let cached_snippets = source_snippets(
            draft_recovery
                .draft
                .as_ref()
                .map_or(loaded.source.as_str(), |draft| draft.source.as_str()),
        );
        let mut state = DocumentState {
            document,
            path: loaded.path,
            title: loaded.title,
            entity: loaded.entity,
            source: loaded.source.clone(),
            revision: loaded.revision,
            generation: loaded.generation,
            scope: scope.clone(),
            schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
            rule_version: VIEW_RULE_VERSION.to_owned(),
            index_version: VIEW_INDEX_VERSION.to_owned(),
            cached_rows: loaded.rows,
            cached_snippets,
            unavailable: None,
            draft: draft_recovery.draft,
            diagnostics: diagnostics(&loaded.source),
            status: draft_status,
            publication: "not-applicable".to_owned(),
            recovery,
        };
        state.refresh_diagnostics();
        for diagnostic in draft_recovery.diagnostics {
            state.diagnostics.push(diagnostic);
        }
        Ok(WorkspaceController {
            workspace_root: root,
            actor,
            scope,
            document,
            clock,
            faults,
            cache,
            state,
            drafts,
            draft_identity: draft_recovery.identity,
            recovered_saves: Vec::new(),
        })
    }

    /// The current document state and its revision labels.
    pub fn state(&self) -> &DocumentState {
        &self.state
    }

    /// Save responses that arrived after their command had already committed.
    pub fn recovered_saves(&self) -> &[String] {
        &self.recovered_saves
    }

    /// Discover every recoverable draft session for this document.
    pub fn available_drafts(&self) -> Result<DraftInventory, UiError> {
        let workspace = self.workspace_handle()?;
        let _guard = workspace.eligibility_guard(self.state.generation)?;
        Ok(self.drafts.discover(self.document))
    }

    /// Recover a selected candidate by claiming an abandoned session or copying
    /// it into this controller's session when another editor still owns it.
    ///
    /// A live owner is never displaced; only its exact candidate bytes are read.
    pub fn recover_draft(&mut self, candidate: &DraftCandidate) -> Result<(), UiError> {
        if self.state.unavailable.is_some() || candidate.draft.document != self.document {
            return Err(UiError::Denied);
        }
        if self.draft_identity.as_ref() == Some(candidate) {
            return Ok(());
        }
        if self.state.draft.is_some() {
            return Err(UiError::Conflict(
                "save or discard the current draft before recovering another session".to_owned(),
            ));
        }
        let workspace = self.workspace_handle()?;
        let _guard = workspace.eligibility_guard(self.state.generation)?;
        let draft = self.drafts.read_candidate(candidate)?;
        let owned = if self
            .drafts
            .adopt_candidate(&workspace, self.state.generation, candidate)?
        {
            candidate.clone()
        } else {
            let owned = self.drafts.persist(
                &workspace,
                self.state.generation,
                &draft,
                DraftWriteIntent::Recover,
            )?;
            // Consume an abandoned original only after the recovery copy is durable.
            // A live independent editor keeps its exact original bytes.
            let abandoned = DraftStore::new(&self.workspace_root);
            if candidate.session_id.is_none()
                || abandoned.adopt_candidate(&workspace, self.state.generation, candidate)?
            {
                abandoned.remove(&workspace, self.state.generation, candidate)?;
            }
            owned
        };
        self.state.diagnostics = diagnostics(&draft.source);
        self.state.cached_snippets = source_snippets(&draft.source);
        self.state.draft = Some(draft);
        self.state.status = "draft recovered".to_owned();
        self.draft_identity = Some(owned);
        Ok(())
    }

    /// Whether a cached panel may still be redisplayed.
    ///
    /// Search results, link lists and claim inspections are caches keyed to the
    /// revision and erasure generation they were derived from. A panel is
    /// current only while this document is available and both labels still
    /// match the state, so an erasure or any newer commit invalidates it.
    pub fn panel_is_current(&self, metadata: &ViewMetadata) -> bool {
        self.state.unavailable.is_none()
            && metadata.revision == self.state.revision
            && metadata.generation == self.state.generation
    }

    /// A cloneable runner for an off-thread recall query.
    pub fn recall_runner(&self) -> RecallRunner {
        RecallRunner {
            workspace_root: self.workspace_root.clone(),
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            cache: self.cache.clone(),
        }
    }

    /// A reader over this controller's workspace.
    ///
    /// The reader shares the controller's clock, fault injector and cache, so a
    /// panel read off the UI thread sees exactly what the controller would.
    pub fn reader(&self) -> ViewReader {
        ViewReader {
            root: self.workspace_root.clone(),
            scope: self.scope.clone(),
            clock: self.clock.clone(),
            faults: self.faults.clone(),
            cache: self.cache.clone(),
        }
    }

    /// Read metadata for a fresh view of the current workspace revision.
    pub fn view_metadata(&self) -> Result<ViewMetadata, UiError> {
        let workspace = self.workspace_handle()?;
        ViewMetadata::capture(&workspace, &self.scope)
    }

    /// Open one handle on this controller's workspace.
    ///
    /// The UI draft store is registered as a retention participant on every
    /// open, so forgetting a note's source can purge the retained draft too.
    fn workspace_handle(&self) -> Result<mneme_store::Workspace, UiError> {
        self.reader().workspace_handle()
    }

    /// The source the editor shows: the draft when one exists, otherwise the
    /// committed source. An unavailable document has no displayable source.
    pub fn draft_source(&self) -> &str {
        if self.state.unavailable.is_some() {
            return "";
        }
        self.state
            .draft
            .as_ref()
            .map(|draft| draft.source.as_str())
            .unwrap_or(&self.state.source)
    }

    /// Set or replace the local draft.
    ///
    /// The draft's command identity covers its content and the revision the
    /// user's view was based on, so saving earlier content again after an
    /// intermediate save is a new command rather than a replay. Text that does
    /// not change the draft creates no draft, and text that returns to the
    /// committed source discards it.
    pub fn set_draft(&mut self, source: impl Into<String>) -> Result<(), UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let source = source.into();
        let is_unchanged = match self.state.draft.as_ref() {
            Some(draft) => draft.source == source,
            None => source == self.state.source,
        };
        if is_unchanged {
            return Ok(());
        }
        if source == self.state.source {
            return self.discard_draft();
        }
        let base_revision = self
            .state
            .draft
            .as_ref()
            .map(|draft| draft.base_revision)
            .unwrap_or(self.state.revision);
        let draft = Draft {
            document: self.document,
            path: self.state.path.clone(),
            title: Some(self.state.title.clone()),
            base_revision,
            source: source.clone(),
            idempotency_key: save_idempotency_key(self.document, base_revision, &source),
        };
        let workspace = self.workspace_handle()?;
        let identity = self
            .drafts
            .save(&workspace, self.state.generation, &draft)?;
        self.state.draft = Some(draft);
        self.draft_identity = Some(identity);
        self.state.diagnostics = diagnostics(&source);
        self.state.cached_snippets = source_snippets(&source);
        self.state.status = "draft".to_owned();
        Ok(())
    }

    /// Drop the recoverable draft and keep the committed source.
    pub fn discard_draft(&mut self) -> Result<(), UiError> {
        if let Some(identity) = self.draft_identity.as_ref()
            && self.drafts.owns(identity)
        {
            let workspace = self.workspace_handle()?;
            let _ = self
                .drafts
                .remove(&workspace, self.state.generation, identity)?;
        }
        self.state.draft = None;
        self.draft_identity = None;
        self.state.cached_snippets = source_snippets(&self.state.source);
        self.state.diagnostics = diagnostics(&self.state.source);
        if self.state.unavailable.is_none() {
            self.state.status = "ready".to_owned();
        }
        Ok(())
    }

    /// Move the draft's base onto the current committed revision.
    ///
    /// A rebase is safe only while the committed source this document pins has
    /// not changed, so the compare-and-swap still protects a concurrent edit of
    /// this note. Otherwise the draft stays and the caller must discard it or
    /// save it as a conflict copy.
    pub fn rebase_draft(&mut self) -> Result<(), UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        if self.state.draft.is_none() {
            return Err(UiError::State("no unsaved draft".to_owned()));
        }
        let mut workspace = self.workspace_handle()?;
        self.rebase_draft_in(&mut workspace)
    }

    /// The draft's base revision when the committed revision is ahead of it.
    ///
    /// `None` means there is no draft, or the draft is already based on the
    /// current committed revision. This is the label the shell shows as "behind
    /// revision N" and the condition [`WorkspaceController::rebase_draft`]
    /// resolves.
    pub fn draft_behind(&self) -> Result<Option<mneme_core::WorkspaceRevisionId>, UiError> {
        let Some(draft) = self.state.draft.as_ref() else {
            return Ok(None);
        };
        let head = self.view_metadata()?.revision;
        Ok((draft.base_revision != head).then_some(draft.base_revision))
    }

    /// Save the draft as a new note beside the original.
    ///
    /// A conflict copy keeps the user's text without overwriting the committed
    /// source it diverged from, so a permanent conflict never strands the draft.
    pub fn save_draft_as_copy(&mut self) -> Result<mneme_core::RecordId, UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let draft = self
            .state
            .draft
            .clone()
            .ok_or_else(|| UiError::State("no unsaved draft".to_owned()))?;
        let mut workspace = self.workspace_handle()?;
        let digest = mneme_core::ContentDigest::of_source_bytes(draft.source.as_bytes());
        let suffix = digest.to_hex().get(..8).unwrap_or("conflict").to_owned();
        let path = conflict_copy_path(&draft.path, &suffix);
        let title = format!("{} (conflict {suffix})", self.state.title);
        if mneme_doc::Documents::new(&mut workspace)
            .document_by_path(&path)?
            .is_some()
        {
            return Err(UiError::Conflict(format!(
                "a note already exists at {path}"
            )));
        }
        let base_revision = workspace.current_revision()?;
        let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
        let request = mneme_doc::ImportRequest {
            base_revision,
            idempotency_key: format!(
                "ui-copy-{}-{}-{}",
                self.document.to_hex(),
                base_revision.to_hex(),
                digest.to_hex()
            ),
            document_id: None,
            path: path.clone(),
            title: Some(title),
            ..request
        };
        let revision = mneme_doc::Documents::new(&mut workspace)
            .save_source(request, draft.source.as_bytes())?;
        if revision.path != path || revision.source_digest != digest {
            return Err(UiError::Conflict(
                "the conflict copy was not committed at its own path; draft retained".to_owned(),
            ));
        }
        let generation = workspace.eligibility_generation()?;
        let cleanup_error = self.remove_saved_draft(&workspace, generation, &draft);
        self.state.draft = None;
        self.draft_identity = None;
        self.state.diagnostics = diagnostics(&self.state.source);
        self.state.cached_snippets = source_snippets(&self.state.source);
        self.state.status = format!("draft saved as a conflict copy at {path}");
        self.cache_committed_view(&mut workspace);
        if let Some(error) = cleanup_error {
            self.state
                .status
                .push_str(&format!("; draft cleanup pending: {error}"));
        }
        Ok(revision.document_id)
    }

    /// Apply one typed UI intent. The adapter resolves canonical IDs and
    /// revalidates revision/generation before any effect.
    pub fn apply(&mut self, intent: UiIntent) -> Result<Option<UiOutcome>, UiError> {
        match intent {
            UiIntent::SaveDraft => self.save_draft().map(Some),
            UiIntent::DiscardDraft => {
                self.discard_draft()?;
                Ok(None)
            }
            UiIntent::RebaseDraft => {
                self.rebase_draft()?;
                Ok(None)
            }
            UiIntent::Refresh => {
                self.refresh()?;
                Ok(None)
            }
            UiIntent::EditProperty {
                selection,
                name,
                value,
            } => self.edit_property(&selection, &name, value).map(Some),
            UiIntent::ChangeBinding { selection, entity } => {
                self.change_binding(&selection, entity).map(Some)
            }
        }
    }

    /// Refresh canonical state without discarding a local draft.
    ///
    /// Only a successful reload may relabel the panes or clear an unavailable
    /// state: a failed refresh keeps the previous revision labels so the caller
    /// retries instead of treating stale content as current, and reports an
    /// erasure or access suppression differently from a transient failure.
    pub fn refresh(&mut self) -> Result<(), UiError> {
        let mut workspace = self.workspace_handle()?;
        match load_document(&mut workspace, self.document, &self.scope) {
            Ok(loaded) => {
                self.apply_loaded_document(&loaded);
                self.state.unavailable = None;
                if self.state.draft.is_none() {
                    self.state.status = "ready".to_owned();
                } else {
                    self.state.status = "draft (base revision changed)".to_owned();
                }
                Ok(())
            }
            Err(error) => {
                self.mark_unavailable(&error);
                Err(error)
            }
        }
    }

    /// Save the current draft through the document coordinator.
    ///
    /// The save publishes the committed bytes through a publication intent
    /// instead of installing the draft in the working file first, so a rejected
    /// save leaves the working file at the committed source rather than leaving
    /// the rejected text behind as an external edit. The draft is retained on
    /// any validation, conflict, or publication-race failure.
    pub fn save_draft(&mut self) -> Result<UiOutcome, UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let mut workspace = self.workspace_handle()?;
        let generation = workspace.eligibility_generation()?;
        if generation != self.state.generation {
            self.refresh()?;
            return Err(UiError::Conflict(
                "erasure/authorization generation changed; draft retained".to_owned(),
            ));
        }
        let draft = self.draft_for_save()?;
        verify_working_draft(&self.workspace_root, &self.state.source, &draft)?;
        let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
        // The attempt comes first: a lost response must replay from its command
        // row even though the commit that recorded it moved the head, so the
        // draft is only rebased after the store refused this exact command.
        let attempt = mneme_doc::Documents::new(&mut workspace)
            .save_source(request.clone(), draft.source.as_bytes());
        match attempt {
            Ok(revision) => self.complete_draft_save(&mut workspace, &draft, revision),
            Err(error) if is_stale_base(&error) => {
                // The document is unchanged since the draft's base, so the base
                // moved for an unrelated commit: rebase and retry once.
                self.rebase_draft_in(&mut workspace)?;
                let draft = self.draft_for_save()?;
                let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
                let revision = mneme_doc::Documents::new(&mut workspace)
                    .save_source(request.clone(), draft.source.as_bytes());
                match revision {
                    Ok(revision) => self.complete_draft_save(&mut workspace, &draft, revision),
                    Err(error) if may_have_committed(&error) => {
                        let revision =
                            self.retry_lost_save(&mut workspace, request, &draft, error)?;
                        self.complete_draft_save(&mut workspace, &draft, revision)
                    }
                    Err(error) => {
                        self.state.status = format!("save failed: {error}");
                        Err(error.into())
                    }
                }
            }
            Err(error) if may_have_committed(&error) => {
                // The command may have committed before its response was lost.
                // Repeating the exact operation replays the recorded outcome
                // from the request fingerprint instead of committing again.
                let revision = self.retry_lost_save(&mut workspace, request, &draft, error)?;
                self.complete_draft_save(&mut workspace, &draft, revision)
            }
            Err(error) => {
                self.state.status = format!("save failed: {error}");
                Err(error.into())
            }
        }
    }

    fn draft_for_save(&self) -> Result<Draft, UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        self.state
            .draft
            .clone()
            .ok_or_else(|| UiError::State("no unsaved draft".to_owned()))
    }

    fn rebase_draft_in(&mut self, workspace: &mut mneme_store::Workspace) -> Result<(), UiError> {
        let Some(draft) = self.state.draft.clone() else {
            return Ok(());
        };
        let _guard = workspace.eligibility_guard(self.state.generation)?;
        let head = workspace.current_revision()?;
        if draft.base_revision == head {
            return Ok(());
        }
        let is_unchanged = self.committed_source_unchanged(workspace, draft.base_revision, head)?;
        if !is_unchanged {
            return Err(UiError::Conflict(
                "the committed source changed since this draft started; discard the draft or save it as a conflict copy"
                    .to_owned(),
            ));
        }
        let rebased = Draft {
            base_revision: head,
            idempotency_key: save_idempotency_key(self.document, head, &draft.source),
            ..draft
        };
        let identity = self
            .drafts
            .save(workspace, self.state.generation, &rebased)?;
        self.state.draft = Some(rebased);
        self.draft_identity = Some(identity);
        self.state.status = "draft rebased".to_owned();
        Ok(())
    }

    /// Whether this document pinned the same committed source at both revisions.
    fn committed_source_unchanged(
        &self,
        workspace: &mneme_store::Workspace,
        base: mneme_core::WorkspaceRevisionId,
        head: mneme_core::WorkspaceRevisionId,
    ) -> Result<bool, UiError> {
        let before = document_source_pin_at(workspace, self.document, base)?;
        let after = document_source_pin_at(workspace, self.document, head)?;
        Ok(matches!((before, after), (Some(before), Some(after)) if before == after))
    }

    fn retry_lost_save(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        request: mneme_doc::ImportRequest,
        draft: &Draft,
        error: mneme_doc::DocumentError,
    ) -> Result<mneme_doc::DocumentRevision, UiError> {
        match mneme_doc::Documents::new(workspace).save_source(request, draft.source.as_bytes()) {
            Ok(revision) => {
                self.recovered_saves.push(error.to_string());
                Ok(revision)
            }
            Err(retry) => {
                self.state.status = format!("save failed: {retry}");
                Err(retry.into())
            }
        }
    }

    fn complete_draft_save(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        draft: &Draft,
        revision: mneme_doc::DocumentRevision,
    ) -> Result<UiOutcome, UiError> {
        let digest = mneme_core::ContentDigest::of_source_bytes(draft.source.as_bytes());
        if revision.document_id != self.document || revision.source_digest != digest {
            return Err(UiError::Conflict(
                "the save did not commit this draft's content; draft retained".to_owned(),
            ));
        }
        let generation = workspace.eligibility_generation()?;
        let cleanup_error = self.remove_saved_draft(workspace, generation, draft);
        self.state.source = draft.source.clone();
        self.state.draft = None;
        self.draft_identity = None;
        self.state.diagnostics = diagnostics(&self.state.source);
        let is_published = revision
            .publications
            .iter()
            .all(|publication| publication.state == mneme_store::PublicationState::Published);
        let mut outcome = UiOutcome {
            revision: revision.workspace_revision,
            generation,
            status: if is_published {
                "committed".to_owned()
            } else {
                "committed; publication pending".to_owned()
            },
            publication: publication_label(&revision.publications),
        };
        if let Some(error) = cleanup_error {
            outcome
                .status
                .push_str(&format!("; draft cleanup pending: {error}"));
        }
        self.state.status = outcome.status.clone();
        self.state.publication = outcome.publication.clone();
        self.state.revision = outcome.revision;
        self.state.generation = outcome.generation;
        self.cache_committed_view(workspace);
        Ok(outcome)
    }

    fn remove_saved_draft(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        draft: &Draft,
    ) -> Option<UiError> {
        self.draft_identity
            .as_ref()
            .filter(|identity| {
                self.drafts.owns(identity)
                    && identity.draft.idempotency_key == draft.idempotency_key
            })
            .and_then(|identity| self.drafts.remove(workspace, generation, identity).err())
    }

    /// Commit one typed entity property, preserving document source bytes.
    pub fn edit_property(
        &mut self,
        selection: &Selection,
        name: &str,
        value: mneme_core::Value,
    ) -> Result<UiOutcome, UiError> {
        let entity_view = self.revalidate_selection(selection)?;
        if !matches!(
            value,
            mneme_core::Value::String(_)
                | mneme_core::Value::Boolean(_)
                | mneme_core::Value::SignedInteger(_)
                | mneme_core::Value::Double(_)
        ) {
            return Err(UiError::State(
                "unsupported typed value is not editable".to_owned(),
            ));
        }
        let entity = self
            .state
            .entity
            .ok_or_else(|| UiError::State("document has no bound entity".to_owned()))?;
        if entity != selection.canonical {
            return Err(UiError::Denied);
        }
        require_editable_property(&entity_view, name, &value)?;
        let mut workspace = self.workspace_handle()?;
        let key = format!(
            "ui-property-{}-{}-{}-{}",
            entity.to_hex(),
            name,
            selection.revision.to_hex(),
            mneme_core::request_fingerprint(&value).to_hex()
        );
        let revision = mneme_doc::Documents::new(&mut workspace).edit_entity_property(
            mneme_doc::EntityPropertyEditRequest {
                actor: &self.actor,
                scope: &self.scope,
                base_revision: selection.revision,
                idempotency_key: &key,
                entity_id: entity,
                property: name,
                value: Some(value),
            },
        )?;
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision;
        self.state.generation = generation;
        self.state.status = format!("property {name} committed");
        self.cache_committed_view(&mut workspace);
        Ok(UiOutcome {
            revision,
            generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// Change the document's literal entity binding through the document service.
    pub fn change_binding(
        &mut self,
        selection: &Selection,
        entity: Option<mneme_core::RecordId>,
    ) -> Result<UiOutcome, UiError> {
        self.revalidate_selection(selection)?;
        if self.state.draft.is_some() {
            return Err(UiError::Conflict(
                "save or discard the source draft before changing binding".to_owned(),
            ));
        }
        let mut workspace = self.workspace_handle()?;
        let key = format!(
            "ui-binding-{}-{}-{}",
            self.document.to_hex(),
            selection.revision.to_hex(),
            match entity {
                Some(entity) => entity.to_hex(),
                None => "none".to_owned(),
            }
        );
        let request = mneme_doc::ImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: selection.revision,
            idempotency_key: key,
            document_id: Some(self.document),
            path: self.state.path.clone(),
            title: Some(self.state.title.clone()),
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
        };
        let revision =
            mneme_doc::Documents::new(&mut workspace).patch_binding(mneme_doc::BindingRequest {
                import: request,
                entity,
                // A binding change is a source edit, so its bytes reach the
                // working file through the publication intent. Leaving the file
                // at the old header would make the next save look like an
                // external edit.
                publish: true,
            })?;
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision.workspace_revision;
        self.state.generation = generation;
        self.state.status = "binding committed".to_owned();
        self.state.publication = publication_label(&revision.publications);
        self.cache_committed_view(&mut workspace);
        Ok(UiOutcome {
            revision: revision.workspace_revision,
            generation,
            status: self.state.status.clone(),
            publication: self.state.publication.clone(),
        })
    }

    /// Build the Rats-facing projection. Projection IDs are separate values
    /// from canonical IDs even when their text happens to match.
    pub fn projection(&self) -> Result<WorkspaceProjection, UiError> {
        // One snapshot supplies the labels and the entities, so a projection is
        // never labelled with a revision that did not produce its contents.
        let workspace = self.workspace_handle()?;
        let snapshot = workspace.snapshot()?;
        Ok(WorkspaceProjection {
            revision: snapshot.revision,
            generation: snapshot.eligibility_generation,
            scope: self.scope.clone(),
            schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
            rule_version: VIEW_RULE_VERSION.to_owned(),
            index_version: VIEW_INDEX_VERSION.to_owned(),
            entities: project_entities(&snapshot, &self.scope),
        })
    }

    /// Read one bounded table page from the current authorized snapshot.
    pub fn table(&self, query: &TableQuery) -> Result<TablePage, UiError> {
        self.reader().table(query)
    }

    /// Read one bounded entity graph from the current authorized snapshot.
    pub fn graph(&self, query: &GraphQuery) -> Result<GraphPage, UiError> {
        self.reader().graph(query)
    }

    /// Inspect one claim with bounded evidence, time, ancestry, and derivation
    /// details. A forgotten or missing target remains explicit.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn claim_inspector(&self, claim: mneme_core::RecordId) -> Result<ClaimInspector, UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        let suppressions = workspace.active_suppressions()?;
        let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let view = memory.view()?;
        inspect_claim_view(&view, claim, &self.scope, metadata, &suppressions)
    }

    /// Inspect the claim reached by one evidence record.
    pub fn evidence_inspector(
        &self,
        evidence_id: mneme_core::RecordId,
    ) -> Result<ClaimInspector, UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        let suppressions = workspace.active_suppressions()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let evidence = match view.evidence(evidence_id) {
            Ok(evidence) => evidence,
            Err(error) => {
                if let Some(reason) = suppression_reason(&suppressions, evidence_id) {
                    return Ok(ClaimInspector::Unavailable {
                        metadata,
                        target: evidence_id,
                        reason,
                    });
                }
                return Err(error.into());
            }
        };
        if evidence.record.scope != self.scope {
            return Err(UiError::Denied);
        }
        self.claim_inspector(evidence.assertion)
    }

    /// Accept one proposal inspected at an exact revision and generation.
    pub fn accept_proposal(
        &mut self,
        inspector: &ClaimInspector,
        rationale: &str,
    ) -> Result<UiOutcome, UiError> {
        self.decide_proposal(inspector, true, rationale)
    }

    /// Reject one proposal, preserving it as a retracted claim with a decision.
    pub fn reject_proposal(
        &mut self,
        inspector: &ClaimInspector,
        rationale: &str,
    ) -> Result<UiOutcome, UiError> {
        self.decide_proposal(inspector, false, rationale)
    }

    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    fn decide_proposal(
        &mut self,
        inspector: &ClaimInspector,
        accept: bool,
        rationale: &str,
    ) -> Result<UiOutcome, UiError> {
        let ClaimInspector::Available {
            metadata,
            explanation,
            ..
        } = inspector
        else {
            return Err(UiError::Conflict(
                "proposal is unavailable under the current access policy".to_owned(),
            ));
        };
        let claim = explanation.assertion.record.record_id;
        let mut workspace = self.workspace_handle()?;
        let current_metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        if current_metadata.revision != metadata.revision
            || current_metadata.generation != metadata.generation
        {
            return Err(UiError::Conflict(
                "proposal base revision or erasure generation is stale; reopen the proposal"
                    .to_owned(),
            ));
        }
        let mut memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let view = memory.view()?;
        let current = validate_current_proposal(&view, claim, &self.scope, explanation)?;
        let batch = proposal_decision_batch(ProposalDecisionOptions {
            metadata,
            accept,
            rationale,
            actor: &self.actor,
            scope: &self.scope,
            claim,
            current: &current.record,
        })?;
        drop(view);
        let outcome = memory
            .commit_at_base(batch, metadata.revision)
            .map_err(proposal_error)?;
        self.state.revision = outcome.revision;
        self.state.generation = outcome.eligibility_generation;
        self.state.status = if accept {
            "proposal accepted".to_owned()
        } else {
            "proposal rejected".to_owned()
        };
        self.cache_committed_view(&mut workspace);
        Ok(UiOutcome {
            revision: outcome.revision,
            generation: outcome.eligibility_generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// List checkpoint records available in the current authorized snapshot.
    pub fn checkpoints(&self) -> Result<Vec<CheckpointSummary>, UiError> {
        self.reader().checkpoints()
    }

    /// Build a read-only checkpoint/resume context. This method never executes
    /// a planned or attempted external action.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn checkpoint_inspector(
        &self,
        checkpoint: mneme_core::RecordId,
    ) -> Result<CheckpointInspection, UiError> {
        self.reader().checkpoint_inspector(checkpoint)
    }

    /// Edit one authored table cell through its explicit property mapping.
    pub fn edit_table_cell(
        &mut self,
        page: &TablePage,
        row: mneme_core::RecordId,
        column: &str,
        value: mneme_core::Value,
    ) -> Result<UiOutcome, UiError> {
        let current = self.view_metadata()?;
        if page.metadata != current {
            self.refresh()?;
            return Err(UiError::Conflict(
                "table page is from a stale revision or erasure generation".to_owned(),
            ));
        }
        if page.metadata.scope != self.scope {
            return Err(UiError::Denied);
        }
        let cell = page
            .cell(row, column)
            .ok_or_else(|| UiError::State("table cell is not present in this page".to_owned()))?;
        let mapping = cell.mapping.clone().ok_or_else(|| {
            UiError::State(
                cell.explanation
                    .clone()
                    .unwrap_or_else(|| "cell is read-only".to_owned()),
            )
        })?;
        if mapping.entity != row {
            return Err(UiError::Denied);
        }
        if !editable_scalar(&value) {
            return Err(UiError::State(
                "unsupported typed value is not editable".to_owned(),
            ));
        }
        if let Some(existing) = cell.typed.as_ref() {
            require_same_scalar_kind(existing, &value)?;
        }
        let mut workspace = self.workspace_handle()?;
        // The page's own revision is the base: an edit acts on the values the
        // user saw, and a commit since then is a conflict, not a silent
        // overwrite of the newer value.
        let base = page.metadata.revision;
        let key = format!(
            "ui-table-{}-{}-{}-{}",
            mapping.entity.to_hex(),
            mapping.property,
            base.to_hex(),
            mneme_core::request_fingerprint(&value).to_hex()
        );
        let revision = mneme_doc::Documents::new(&mut workspace).edit_entity_property(
            mneme_doc::EntityPropertyEditRequest {
                actor: &self.actor,
                scope: &self.scope,
                base_revision: base,
                idempotency_key: &key,
                entity_id: mapping.entity,
                property: &mapping.property,
                value: Some(value),
            },
        )?;
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision;
        self.state.generation = generation;
        self.state.status = format!("table cell {} committed", mapping.property);
        self.cache_committed_view(&mut workspace);
        Ok(UiOutcome {
            revision,
            generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// Reload the committed document after a mutation.
    ///
    /// Relabelling without reloading would show prose from one revision under
    /// another revision's label, and clearing the availability gate here would
    /// let an unrelated commit re-open an erased note. Only a successful reload
    /// updates the labels or clears the gate; a failed one is reported in the
    /// status and leaves the previous labels for the caller to retry.
    fn cache_committed_view(&mut self, workspace: &mut mneme_store::Workspace) {
        match load_document(workspace, self.document, &self.scope) {
            Ok(loaded) => {
                self.apply_loaded_document(&loaded);
                self.state.unavailable = None;
            }
            Err(error) => self.mark_unavailable(&error),
        }
    }

    /// Adopt one successfully loaded document, including its draft-derived cache.
    fn apply_loaded_document(&mut self, loaded: &LoadedDocument) {
        self.state.path = loaded.path.clone();
        self.state.title = loaded.title.clone();
        self.state.entity = loaded.entity;
        self.state.source = loaded.source.clone();
        self.state.revision = loaded.revision;
        self.state.generation = loaded.generation;
        self.state.scope = self.scope.clone();
        self.state.schema_version = mneme_core::wire::PRODUCTION_SCHEMA_VERSION;
        self.state.rule_version = VIEW_RULE_VERSION.to_owned();
        self.state.index_version = VIEW_INDEX_VERSION.to_owned();
        self.state.cached_rows = loaded.rows.clone();
        self.state.cached_snippets = source_snippets(
            self.state
                .draft
                .as_ref()
                .map_or(self.state.source.as_str(), |draft| draft.source.as_str()),
        );
        let effective = self
            .state
            .draft
            .as_ref()
            .map_or(self.state.source.as_str(), |draft| draft.source.as_str());
        self.state.diagnostics = diagnostics(effective);
    }

    /// Record that the open document cannot be redisplayed.
    ///
    /// An erasure or authorization suppression drops every copy the model
    /// holds, including the retained draft, and reports the policy reason. Any
    /// other failure is transient: the content and its labels stay, and the
    /// caller sees the real error instead of an erasure claim.
    fn mark_unavailable(&mut self, error: &UiError) {
        if !is_policy_unavailable(error) {
            let previous = self.state.status.clone();
            self.state.status = format!("{previous}; refresh failed: {error}");
            return;
        }
        self.state.path = "<unavailable>".to_owned();
        self.state.title = "Unavailable".to_owned();
        self.state.entity = None;
        self.state.source.clear();
        self.state.diagnostics.clear();
        self.state.cached_rows.clear();
        self.state.cached_snippets.clear();
        self.state.draft = None;
        self.draft_identity = None;
        self.state.unavailable =
            Some("content is unavailable under current access and erasure policy".to_owned());
        self.state.status = "unavailable".to_owned();
    }

    /// Validate one component selection against the current revision and scope.
    fn revalidate_selection(&mut self, selection: &Selection) -> Result<ProjectedEntity, UiError> {
        let workspace = self.workspace_handle()?;
        let revision = workspace.current_revision()?;
        let generation = workspace.eligibility_generation()?;
        if selection.revision != revision || selection.generation != generation {
            self.refresh()?;
            return Err(UiError::Conflict(
                "selection is from a stale revision or erasure generation".to_owned(),
            ));
        }
        let snapshot = workspace.snapshot()?;
        let entity = project_entities(&snapshot, &self.scope)
            .into_iter()
            .find(|entity| {
                entity.canonical == selection.canonical && entity.projection == selection.projection
            })
            .ok_or(UiError::Denied)?;
        Ok(entity)
    }
}

/// A cloneable, read-only view over one workspace root and authorized scope.
///
/// A reader holds no mutable state. Every read opens a short-lived handle whose
/// verified-record facts come from one shared cache, so the shell can move a
/// panel read into a background task while the controller stays on the UI
/// thread (DesktopAudit-10).
#[derive(Clone)]
pub struct ViewReader {
    root: std::path::PathBuf,
    scope: mneme_core::ScopeId,
    clock: std::sync::Arc<dyn mneme_store::Clock>,
    faults: std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: mneme_store::SharedRecordCache,
}

impl std::fmt::Debug for ViewReader {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ViewReader")
            .field("root", &self.root)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

impl ViewReader {
    /// Read views over `root` for `scope` with the process-default clock and
    /// fault injector.
    pub fn open(
        root: impl AsRef<std::path::Path>,
        scope: mneme_core::ScopeId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        ViewReader {
            root: root.as_ref().to_path_buf(),
            scope,
            clock: std::sync::Arc::new(mneme_store::SystemClock),
            faults: std::sync::Arc::new(mneme_store::NoFaults),
            cache,
        }
    }

    /// Read one bounded table page from the current authorized snapshot.
    pub fn table(&self, query: &TableQuery) -> Result<TablePage, UiError> {
        let workspace = self.workspace_handle()?;
        build_table_page(&workspace, &self.scope, query)
    }

    /// Read one bounded entity graph from the current authorized snapshot.
    pub fn graph(&self, query: &GraphQuery) -> Result<GraphPage, UiError> {
        let workspace = self.workspace_handle()?;
        build_graph_page(&workspace, &self.scope, query)
    }

    /// List checkpoint records available in the current authorized snapshot.
    pub fn checkpoints(&self) -> Result<Vec<CheckpointSummary>, UiError> {
        let workspace = self.workspace_handle()?;
        let snapshot = workspace.snapshot()?;
        let mut checkpoints = snapshot
            .records
            .iter()
            .filter(|record| {
                record.scope == self.scope && record.kind == mneme_core::RecordKind::Checkpoint
            })
            .map(|record| CheckpointSummary {
                checkpoint: record.record_id,
                goal: record
                    .payload
                    .get("goal")
                    .and_then(mneme_core::Value::as_string)
                    .unwrap_or("<unnamed task>")
                    .to_owned(),
                state: record
                    .payload
                    .get("state")
                    .and_then(mneme_core::Value::as_symbol)
                    .map_or("unknown", |symbol| symbol.as_str())
                    .to_owned(),
            })
            .collect::<Vec<_>>();
        checkpoints.sort_by_key(|checkpoint| checkpoint.checkpoint.to_hex());
        Ok(checkpoints)
    }

    /// Build a read-only checkpoint/resume context. This method never executes
    /// a planned or attempted external action.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn checkpoint_inspector(
        &self,
        checkpoint: mneme_core::RecordId,
    ) -> Result<CheckpointInspection, UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let view = memory.view()?;
        let record = view.record(checkpoint)?;
        if record.kind != mneme_core::RecordKind::Checkpoint {
            return Err(UiError::Denied);
        }
        if record.scope != self.scope {
            return Err(UiError::Denied);
        }
        let (checkpoint_revision, episode_ids, verified_ids) =
            view.checkpoint_revision(checkpoint)?;
        let goal = checkpoint_goal(record);
        let state = checkpoint_state(record);
        let note = checkpoint_note(record);
        let verified_ids = verified_ids
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        let episodes = checkpoint_episode_groups(&view, episode_ids, &verified_ids, &self.scope)?;
        let current_revision = view.revision();
        Ok(CheckpointInspection {
            metadata,
            checkpoint,
            goal,
            state,
            note,
            checkpoint_revision,
            current_revision,
            revision_changed: checkpoint_revision != current_revision,
            planned: episodes.planned,
            attempts: episodes.attempts,
            observations: episodes.observations,
            outcomes: episodes.outcomes,
            other: episodes.other,
            verified_outcomes: verified_ids.into_iter().collect(),
            unresolved_attempts: episodes.unresolved_attempts,
        })
    }

    /// Open one handle on this reader's workspace.
    fn workspace_handle(&self) -> Result<mneme_store::Workspace, UiError> {
        open_workspace_with(&self.root, &self.clock, &self.faults, &self.cache)
    }
}

struct LoadedDocument {
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    path: String,
    title: String,
    entity: Option<mneme_core::RecordId>,
    source: String,
    rows: Vec<ProjectedEntity>,
}

fn load_document(
    workspace: &mut mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<LoadedDocument, UiError> {
    let snapshot = require_document_scope(workspace, document, scope)?;
    let documents = mneme_doc::Documents::new(workspace);
    let view = documents.document(document)?;
    if let Some(source) = snapshot
        .records
        .iter()
        .find(|record| record.record_id == view.source.source)
        && source.scope != *scope
    {
        return Err(UiError::Denied);
    }
    let source = String::from_utf8(documents.source_bytes(document)?)
        .map_err(|_| UiError::State("document source is not UTF-8".to_owned()))?;
    Ok(LoadedDocument {
        revision: snapshot.revision,
        generation: snapshot.eligibility_generation,
        path: view.path.unwrap_or_else(|| "<document>".to_owned()),
        title: view.title,
        entity: view.entity,
        source,
        rows: project_entities(&snapshot, scope),
    })
}

fn require_document_scope(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_store::Snapshot, UiError> {
    let snapshot = workspace.snapshot()?;
    let record = snapshot
        .records
        .iter()
        .find(|record| {
            record.record_id == document && record.kind == mneme_core::RecordKind::Document
        })
        .ok_or(mneme_doc::DocumentError::Missing(document))?;
    if record.scope != *scope {
        return Err(UiError::Denied);
    }
    Ok(snapshot)
}

fn project_entities(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> Vec<ProjectedEntity> {
    let mut entities = Vec::with_capacity(snapshot.records.len());
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
    {
        let label = record
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
            .unwrap_or("<unlabelled>")
            .to_owned();
        let properties = record
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|(key, value)| {
                        key.as_symbol().map(|name| {
                            PropertyControl::from_value(name.as_str().to_owned(), value.clone())
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        entities.push(ProjectedEntity {
            projection: ProjectionId(format!("component.{}", record.record_id)),
            canonical: record.record_id,
            label,
            editable_properties: properties,
        });
    }
    entities
}

fn editable_scalar(value: &mneme_core::Value) -> bool {
    matches!(
        value,
        mneme_core::Value::String(_)
            | mneme_core::Value::Boolean(_)
            | mneme_core::Value::SignedInteger(_)
            | mneme_core::Value::Double(_)
    )
}

fn table_display(value: &mneme_core::Value) -> String {
    value
        .as_string()
        .map_or_else(|| mneme_core::text::render(value), str::to_owned)
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn build_table_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &TableQuery,
) -> Result<TablePage, UiError> {
    let (limit, filter) = validate_table_query(query)?;
    let snapshot = workspace.snapshot()?;
    let metadata = ViewMetadata::from_snapshot(&snapshot, scope);
    let (property_names, documents_by_entity) = table_schema_data(&snapshot, scope);
    let columns = table_columns(&property_names);
    let mut rows = table_rows(&snapshot, scope, &property_names, &documents_by_entity);
    if let Some(filter) = filter {
        rows.retain(|row| {
            row.label.to_lowercase().contains(&filter)
                || row
                    .cells
                    .iter()
                    .any(|cell| cell.display.to_lowercase().contains(&filter))
        });
    }
    let total_matching = rows.len();
    sort_table_rows(&mut rows, &columns, query.sort.as_ref())?;
    let rows = rows.into_iter().skip(query.offset).take(limit).collect();
    Ok(TablePage {
        metadata,
        columns,
        rows,
        total_matching,
        offset: query.offset,
        limit,
        // Rows are filtered and sorted before the page is cut, so one page's
        // order is the whole matching result's order.
        ordering: OrderingCoverage::FullResult,
    })
}

fn validate_table_query(query: &TableQuery) -> Result<(usize, Option<String>), UiError> {
    if query.limit == 0 {
        return Err(UiError::State(
            "table page size must be positive".to_owned(),
        ));
    }
    let limit = query.limit.min(TABLE_MAX_LIMIT);
    let filter = match query.filter.as_ref() {
        Some(filter) if filter.text.chars().count() > TABLE_MAX_FILTER_CHARS => {
            return Err(UiError::State(format!(
                "table filter exceeds {TABLE_MAX_FILTER_CHARS} characters"
            )));
        }
        Some(filter) if !filter.text.trim().is_empty() => Some(filter.text.to_lowercase()),
        _ => None,
    };
    Ok((limit, filter))
}

fn table_schema_data(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeMap<mneme_core::RecordId, usize>,
) {
    let mut property_names = std::collections::BTreeSet::new();
    let mut documents_by_entity = std::collections::BTreeMap::new();
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope)
    {
        match record.kind {
            mneme_core::RecordKind::Entity => {
                if let Some(properties) = record
                    .payload
                    .get("properties")
                    .and_then(mneme_core::Value::as_dictionary)
                {
                    for key in properties.keys().filter_map(mneme_core::Value::as_symbol) {
                        property_names.insert(key.as_str().to_owned());
                    }
                }
            }
            mneme_core::RecordKind::Document => {
                if let Ok(document) = mneme_doc::DocumentView::parse(record.clone())
                    && let Some(entity) = document.entity
                {
                    *documents_by_entity.entry(entity).or_insert(0) += 1;
                }
            }
            _ => {}
        }
    }
    (property_names, documents_by_entity)
}

fn table_columns(property_names: &std::collections::BTreeSet<String>) -> Vec<TableColumn> {
    let mut columns = property_names
        .iter()
        .map(|name| TableColumn {
            id: format!("property:{name}"),
            label: name.clone(),
            kind: TableColumnKind::AuthoredProperty,
        })
        .collect::<Vec<_>>();
    columns.push(TableColumn {
        id: "computed:bound-documents".to_owned(),
        label: "Bound documents".to_owned(),
        kind: TableColumnKind::BoundDocuments,
    });
    columns
}

fn table_rows(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    property_names: &std::collections::BTreeSet<String>,
    documents_by_entity: &std::collections::BTreeMap<mneme_core::RecordId, usize>,
) -> Vec<TableRow> {
    snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
        .map(|record| table_entity_row(record, property_names, documents_by_entity))
        .collect()
}

fn table_entity_row(
    record: &mneme_core::RecordEnvelope,
    property_names: &std::collections::BTreeSet<String>,
    documents_by_entity: &std::collections::BTreeMap<mneme_core::RecordId, usize>,
) -> TableRow {
    let label = record
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<unlabelled>")
        .to_owned();
    let properties = record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .cloned()
        .unwrap_or_default();
    let mut cells = property_names
        .iter()
        .map(|name| table_property_cell(record.record_id, name, &properties))
        .collect::<Vec<_>>();
    cells.push(table_document_cell(
        documents_by_entity
            .get(&record.record_id)
            .copied()
            .unwrap_or(0),
    ));
    TableRow {
        projection: ProjectionId(format!("component.{}", record.record_id)),
        canonical: record.record_id,
        label,
        cells,
    }
}

fn table_property_cell(
    entity: mneme_core::RecordId,
    name: &str,
    properties: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> TableCell {
    let (display, typed, mapping, explanation) = match properties
        .get(&mneme_core::Value::symbol(name.to_owned()))
    {
        Some(value) if editable_scalar(value) => (
            table_display(value),
            Some(value.clone()),
            Some(TableCellMapping {
                entity,
                property: name.to_owned(),
            }),
            None,
        ),
        Some(value) => (
            table_display(value),
            Some(value.clone()),
            None,
            Some("unsupported typed property; inspect as data, not an editable string".to_owned()),
        ),
        None => (
            String::new(),
            None,
            None,
            Some(
                "property is absent; add it through the property editor before editing".to_owned(),
            ),
        ),
    };
    TableCell {
        column: format!("property:{name}"),
        display,
        typed,
        mapping,
        explanation,
    }
}

fn table_document_cell(documents: usize) -> TableCell {
    TableCell {
        column: "computed:bound-documents".to_owned(),
        display: documents.to_string(),
        typed: Some(mneme_core::Value::integer(documents as i64)),
        mapping: None,
        explanation: Some(
            "computed from document bindings; edit bound documents or authored entity properties"
                .to_owned(),
        ),
    }
}

fn sort_table_rows(
    rows: &mut [TableRow],
    columns: &[TableColumn],
    sort: Option<&TableSort>,
) -> Result<(), UiError> {
    if let Some(sort) = sort {
        if !columns.iter().any(|column| column.id == sort.column) {
            return Err(UiError::State(format!(
                "unknown table column {}",
                sort.column
            )));
        }
        rows.sort_by(|left, right| {
            let left_key = left
                .cells
                .iter()
                .find(|cell| cell.column == sort.column)
                .and_then(|cell| cell.typed.as_ref());
            let right_key = right
                .cells
                .iter()
                .find(|cell| cell.column == sort.column)
                .and_then(|cell| cell.typed.as_ref());
            let order = left_key
                .cmp(&right_key)
                .then_with(|| left.canonical.to_hex().cmp(&right.canonical.to_hex()));
            if sort.descending {
                order.reverse()
            } else {
                order
            }
        });
    } else {
        rows.sort_by_key(|left| left.canonical.to_hex());
    }
    Ok(())
}

/// A workspace clock shared by every handle one caller opens.
struct SharedClock(std::sync::Arc<dyn mneme_store::Clock>);

impl mneme_store::Clock for SharedClock {
    fn now(&self) -> mneme_core::Timestamp {
        self.0.now()
    }
}

/// A fault injector shared by every handle one caller opens.
struct SharedFaults(std::sync::Arc<dyn mneme_store::FaultInjector>);

impl mneme_store::FaultInjector for SharedFaults {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        self.0.inject(point)
    }
}

/// Open one workspace with the process defaults and register the UI stores.
pub(crate) fn open_workspace(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    let clock: std::sync::Arc<dyn mneme_store::Clock> =
        std::sync::Arc::new(mneme_store::SystemClock);
    let faults: std::sync::Arc<dyn mneme_store::FaultInjector> =
        std::sync::Arc::new(mneme_store::NoFaults);
    open_workspace_with(root, &clock, &faults, cache)
}

fn open_workspace_with(
    root: &std::path::Path,
    clock: &std::sync::Arc<dyn mneme_store::Clock>,
    faults: &std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    let mut workspace = mneme_store::Workspace::open_with_cache(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(SharedClock(clock.clone())),
            Box::new(SharedFaults(faults.clone())),
        ),
        cache.clone(),
    )?;
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: DRAFT_PARTICIPANT_NAME.to_owned(),
        storage_role: "document-keyed-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: DraftStore::INVENTORY_LOCATOR.to_owned(),
    })?;
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: DRAFT_SESSION_PARTICIPANT_NAME.to_owned(),
        storage_role: "document-session-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: DraftStore::INVENTORY_LOCATOR.to_owned(),
    })?;
    Ok(workspace)
}

/// The registered name of the UI draft store.
pub const DRAFT_PARTICIPANT_NAME: &str = "mneme-desktop-drafts";
/// The registered name of the session/version draft inventory.
pub const DRAFT_SESSION_PARTICIPANT_NAME: &str = "mneme-desktop-draft-sessions";

/// Run startup recovery and report a failure without aborting.
pub(crate) fn recover_workspace(workspace: &mut mneme_store::Workspace) -> Option<String> {
    workspace
        .recover()
        .err()
        .map(|error| format!("workspace recovery failed: {error}"))
}

/// Whether a load failure is an access or erasure suppression.
fn is_policy_unavailable(error: &UiError) -> bool {
    match error {
        UiError::Denied => true,
        UiError::Store(mneme_store::Failure::RetentionSuppressed { .. }) => true,
        UiError::Document(mneme_doc::DocumentError::Missing(_)) => true,
        UiError::Document(mneme_doc::DocumentError::Diagnostics(diagnostics)) => diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "source-unavailable"),
        UiError::Store(_)
        | UiError::Engine(_)
        | UiError::Document(_)
        | UiError::State(_)
        | UiError::Conflict(_)
        | UiError::Io(_)
        | UiError::Json(_) => false,
    }
}

/// Whether a failed save could have committed before its response was lost.
pub(crate) fn may_have_committed(error: &mneme_doc::DocumentError) -> bool {
    matches!(
        error,
        mneme_doc::DocumentError::Io(_)
            | mneme_doc::DocumentError::Store(
                mneme_store::Failure::InjectedFault(_)
                    | mneme_store::Failure::Io { .. }
                    | mneme_store::Failure::Sqlite(_)
                    | mneme_store::Failure::Integrity { .. }
                    | mneme_store::Failure::MissingBlob { .. }
                    | mneme_store::Failure::CorruptBlob { .. }
            )
    )
}

/// Whether a document operation was refused because its base moved.
fn is_stale_base(error: &mneme_doc::DocumentError) -> bool {
    matches!(
        error,
        mneme_doc::DocumentError::Store(mneme_store::Failure::StaleBase { .. })
    )
}

/// The command identity of one save of `document` from `base`.
///
/// The key covers the operation, the document, the revision the user's view was
/// based on, and the exact bytes, so re-saving earlier content after an
/// intermediate save is a new command and a lost-response retry is not.
fn save_idempotency_key(
    document: mneme_core::RecordId,
    base: mneme_core::WorkspaceRevisionId,
    source: &str,
) -> String {
    let digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
    format!(
        "ui-save-{}-{}-{}",
        document.to_hex(),
        base.to_hex(),
        digest.to_hex()
    )
}

/// The path a conflict copy of `path` takes, keeping its directory and suffix.
fn conflict_copy_path(path: &str, suffix: &str) -> String {
    let (directory, name) = match path.rsplit_once('/') {
        Some((directory, name)) => (format!("{directory}/"), name.to_owned()),
        None => (String::new(), path.to_owned()),
    };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_owned(), format!(".{extension}")),
        None => (name, String::new()),
    };
    format!("{directory}{stem}.conflict-{suffix}{extension}")
}

/// The source this document pinned at one workspace revision.
fn document_source_pin_at(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<Option<mneme_doc::SourcePin>, UiError> {
    let snapshot = workspace.snapshot_at(revision, None)?;
    let Some(record) = snapshot
        .records
        .iter()
        .find(|record| {
            record.record_id == document && record.kind == mneme_core::RecordKind::Document
        })
        .cloned()
    else {
        return Ok(None);
    };
    let view = match mneme_doc::DocumentView::parse(record) {
        Ok(view) => view,
        Err(_) => return Ok(None),
    };
    let mut pin = view.source;
    if !view.source_is_pinned
        && let Some(source) = snapshot.records.iter().find(|record| {
            record.record_id == pin.source && record.kind == mneme_core::RecordKind::SourceRevision
        })
    {
        pin.revision = source.revision_id;
    }
    Ok(Some(pin))
}

/// Refuse an edit that would turn a typed or read-only property into a string.
fn require_editable_property(
    entity: &ProjectedEntity,
    name: &str,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    let Some(control) = entity
        .editable_properties
        .iter()
        .find(|control| control.name == name)
    else {
        return Ok(());
    };
    if !control.editable {
        return Err(UiError::State(format!(
            "property {name} is read-only typed data and cannot be edited as a value"
        )));
    }
    require_same_scalar_kind(&control.value, value)
}

/// Require a replacement value to keep the existing scalar type.
fn require_same_scalar_kind(
    existing: &mneme_core::Value,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    if std::mem::discriminant(existing) == std::mem::discriminant(value) {
        return Ok(());
    }
    Err(UiError::State(format!(
        "property holds a {} value; an edit must supply that type",
        mneme_core::text::render(existing)
    )))
}

fn verify_working_draft(
    root: &std::path::Path,
    source: &str,
    draft: &Draft,
) -> Result<(), UiError> {
    let working = root
        .join("working")
        .join(draft.path.trim_start_matches('/'));
    if let Ok(existing) = std::fs::read(&working)
        && existing != source.as_bytes()
        && existing != draft.source.as_bytes()
    {
        return Err(UiError::Conflict(
            "working file changed externally; draft retained".to_owned(),
        ));
    }
    Ok(())
}

fn draft_import_request(
    actor: &str,
    scope: &mneme_core::ScopeId,
    document: mneme_core::RecordId,
    draft: &Draft,
) -> mneme_doc::ImportRequest {
    mneme_doc::ImportRequest {
        actor: actor.to_owned(),
        scope: scope.clone(),
        base_revision: draft.base_revision,
        idempotency_key: draft.idempotency_key.clone(),
        document_id: Some(document),
        path: draft.path.clone(),
        title: draft.title.clone(),
        policy: mneme_doc::DocumentPolicy {
            allowed_roots: vec![String::new()],
            max_depth: 8,
            max_inputs: 64,
            max_total_source_bytes: 4 * 1024 * 1024,
            max_expanded_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
        render_config: mneme_doc::RenderConfig {
            version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
            include_entity_metadata: true,
            max_output_bytes: 8 * 1024 * 1024,
            max_time_ms: 1_000,
        },
    }
}

fn checkpoint_goal(record: &mneme_core::RecordEnvelope) -> String {
    record
        .payload
        .get("goal")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<unnamed task>")
        .to_owned()
}

fn checkpoint_state(record: &mneme_core::RecordEnvelope) -> String {
    record
        .payload
        .get("state")
        .and_then(mneme_core::Value::as_symbol)
        .map_or("unknown", |symbol| symbol.as_str())
        .to_owned()
}

fn checkpoint_note(record: &mneme_core::RecordEnvelope) -> Option<String> {
    record
        .payload
        .get("note")
        .and_then(mneme_core::Value::as_string)
        .map(str::to_owned)
}

fn checkpoint_episode_groups(
    view: &mneme_memory::View,
    episode_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    verified_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    scope: &mneme_core::ScopeId,
) -> Result<CheckpointEpisodeGroups, UiError> {
    let capacity = episode_ids.len();
    let mut groups = CheckpointEpisodeGroups {
        planned: Vec::with_capacity(capacity),
        attempts: Vec::with_capacity(capacity),
        observations: Vec::with_capacity(capacity),
        outcomes: Vec::with_capacity(capacity),
        other: Vec::with_capacity(capacity),
        unresolved_attempts: Vec::with_capacity(capacity),
    };
    for episode_id in episode_ids {
        let is_verified = verified_ids.contains(&episode_id);
        let (episode_type, entry) = checkpoint_episode_entry(view, episode_id, scope, is_verified)?;
        match episode_type {
            mneme_memory::EpisodeType::Intent => groups.planned.push(entry),
            mneme_memory::EpisodeType::Attempt => {
                if !is_verified {
                    groups.unresolved_attempts.push(episode_id);
                }
                groups.attempts.push(entry);
            }
            mneme_memory::EpisodeType::Observation => groups.observations.push(entry),
            mneme_memory::EpisodeType::Outcome => groups.outcomes.push(entry),
            _ => groups.other.push(entry),
        }
    }
    groups.unresolved_attempts.sort_by_key(|id| id.to_hex());
    Ok(groups)
}

fn checkpoint_episode_entry(
    view: &mneme_memory::View,
    episode_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    verified: bool,
) -> Result<(mneme_memory::EpisodeType, CheckpointEpisode), UiError> {
    let episode = view.episode(episode_id)?;
    if episode.record.scope != *scope {
        return Err(UiError::Denied);
    }
    if let Some(source) = episode.source
        && let Ok(source_record) = view.record(source)
        && source_record.scope != *scope
    {
        return Err(UiError::Denied);
    }
    for related in &episode.related {
        if let Ok(related_record) = view.record(*related)
            && related_record.scope != *scope
        {
            return Err(UiError::Denied);
        }
    }
    let episode_type = episode.episode_type;
    let entry = CheckpointEpisode {
        record: episode_id,
        episode_type: episode_type.name().to_owned(),
        actor: episode.actor,
        occurred: episode.occurred,
        recorded: episode.record.recorded,
        summary: episode.summary,
        source: episode.source,
        related: episode.related.into_iter().collect(),
        verified,
    };
    Ok((episode_type, entry))
}

type ClaimEvidenceDetails = std::collections::BTreeMap<mneme_core::RecordId, (String, String)>;

fn validate_current_proposal(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    explanation: &mneme_memory::Explanation,
) -> Result<mneme_memory::AssertionView, UiError> {
    let current = view.assertion(claim)?;
    if current.record.scope != *scope {
        return Err(UiError::Denied);
    }
    if current.lifecycle != mneme_core::Lifecycle::Proposed {
        return Err(UiError::Conflict(
            "proposal is no longer proposed; reopen the current claim".to_owned(),
        ));
    }
    if current.record.revision_id != explanation.assertion.record.revision_id {
        return Err(UiError::Conflict(
            "proposal revision changed; reopen the proposal".to_owned(),
        ));
    }
    Ok(current)
}

struct ProposalDecisionOptions<'a> {
    metadata: &'a ViewMetadata,
    accept: bool,
    rationale: &'a str,
    actor: &'a str,
    scope: &'a mneme_core::ScopeId,
    claim: mneme_core::RecordId,
    current: &'a mneme_core::RecordEnvelope,
}

fn proposal_decision_batch(
    options: ProposalDecisionOptions<'_>,
) -> Result<mneme_memory::Batch, UiError> {
    let ProposalDecisionOptions {
        metadata,
        accept,
        rationale,
        actor,
        scope,
        claim,
        current,
    } = options;
    let action = if accept { "accept" } else { "reject" };
    let rationale = if rationale.trim().is_empty() {
        if accept {
            "accepted from the desktop proposal view"
        } else {
            "rejected from the desktop proposal view"
        }
    } else {
        rationale.trim()
    };
    let seed = format!("{action}:{claim}:{}:{actor}", metadata.revision);
    let decision_id = derived_record_id(&format!("proposal-decision:{seed}"))?;
    let decision_revision = derived_revision_id(&format!("proposal-decision-rev:{seed}"))?;
    let revised_revision = derived_revision_id(&format!("proposal-revised-rev:{seed}"))?;
    let (decision_kind, lifecycle, outcome) = if accept {
        (
            mneme_memory::DecisionKind::Acceptance,
            mneme_core::Lifecycle::Accepted,
            "accepted",
        )
    } else {
        (
            mneme_memory::DecisionKind::Retraction,
            mneme_core::Lifecycle::Retracted,
            "retracted",
        )
    };
    let decision = mneme_memory::build_decision(
        decision_id,
        decision_revision,
        scope,
        mneme_memory::DecisionOptions {
            kind: decision_kind,
            target: claim,
            actor,
            policy: "desktop-ui/v1",
            input_revision: metadata.revision,
            outcome,
            rationale,
            evidence: &[],
            related: &[],
        },
    );
    let revised = mneme_memory::build_assertion_revision(
        current,
        revised_revision,
        lifecycle,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    Ok(mneme_memory::Batch {
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key: format!("ui-proposal-{action}-{claim}-{}", metadata.revision),
        records: vec![decision, revised],
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })
}

fn inspect_claim_view(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    metadata: ViewMetadata,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<ClaimInspector, UiError> {
    let assertion = match view.assertion(claim) {
        Ok(assertion) => assertion,
        Err(error) => {
            if let Some(reason) = suppression_reason(suppressions, claim) {
                return Ok(ClaimInspector::Unavailable {
                    metadata,
                    target: claim,
                    reason,
                });
            }
            return Err(error.into());
        }
    };
    if assertion.record.scope != *scope {
        return Err(UiError::Denied);
    }
    let details = match claim_evidence_details(view, &assertion, scope, &metadata, suppressions)? {
        Ok(details) => details,
        Err(unavailable) => return Ok(unavailable),
    };
    let explanation = view.explain(
        claim,
        mneme_memory::Policy {
            max_explanation_nodes: INSPECTOR_MAX_NODES,
            max_excerpt_bytes: INSPECTOR_MAX_EXCERPT_BYTES,
        },
    )?;
    validate_claim_explanation(view, &explanation, scope)?;
    let (evidence, ancestry_roots) = claim_explanation_evidence(&explanation, &details);
    Ok(ClaimInspector::Available {
        metadata,
        explanation: Box::new(explanation),
        evidence,
        ancestry_roots,
    })
}

fn claim_evidence_details(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    scope: &mneme_core::ScopeId,
    metadata: &ViewMetadata,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<Result<ClaimEvidenceDetails, ClaimInspector>, UiError> {
    let mut details = ClaimEvidenceDetails::new();
    let max_details = assertion.evidence.len();
    for evidence_id in &assertion.evidence {
        if details.len() >= max_details {
            break;
        }
        let evidence = match view.evidence(*evidence_id) {
            Ok(evidence) => evidence,
            Err(error) => {
                if let Some(reason) = suppression_reason(suppressions, *evidence_id) {
                    return Ok(Err(ClaimInspector::Unavailable {
                        metadata: metadata.clone(),
                        target: *evidence_id,
                        reason,
                    }));
                }
                return Err(error.into());
            }
        };
        if evidence.record.scope != *scope {
            return Err(UiError::Denied);
        }
        let source = match view.evidence_source(&evidence) {
            Ok(source) => source,
            Err(error) => {
                if let Some(reason) = suppression_reason(suppressions, evidence.source) {
                    return Ok(Err(ClaimInspector::Unavailable {
                        metadata: metadata.clone(),
                        target: evidence.source,
                        reason,
                    }));
                }
                return Err(error.into());
            }
        };
        if source.record.scope != *scope {
            return Err(UiError::Denied);
        }
        details.insert(
            *evidence_id,
            (
                match evidence.relation {
                    mneme_memory::SupportRelation::Supports => "supports",
                    mneme_memory::SupportRelation::Challenges => "challenges",
                }
                .to_owned(),
                evidence.origin.symbol().to_owned(),
            ),
        );
    }
    Ok(Ok(details))
}

fn validate_claim_explanation(
    view: &mneme_memory::View,
    explanation: &mneme_memory::Explanation,
    scope: &mneme_core::ScopeId,
) -> Result<(), UiError> {
    for decision in &explanation.decisions {
        if decision.record.scope != *scope {
            return Err(UiError::Denied);
        }
    }
    for derivation in &explanation.derivations {
        if view.derivation(derivation.derivation)?.record.scope != *scope {
            return Err(UiError::Denied);
        }
    }
    for (source, _) in &explanation.corroboration.roots {
        if let Ok(record) = view.record(*source)
            && record.scope != *scope
        {
            return Err(UiError::Denied);
        }
    }
    Ok(())
}

fn claim_explanation_evidence(
    explanation: &mneme_memory::Explanation,
    details: &ClaimEvidenceDetails,
) -> (
    Vec<ClaimEvidence>,
    Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
) {
    let evidence = explanation
        .evidence
        .iter()
        .map(|item| {
            let (relation, origin) = details
                .get(&item.evidence)
                .cloned()
                .unwrap_or_else(|| ("unknown".to_owned(), "unknown".to_owned()));
            ClaimEvidence {
                evidence: item.evidence,
                relation,
                origin,
                explanation: item.clone(),
            }
        })
        .collect();
    let ancestry_roots = explanation
        .evidence
        .iter()
        .flat_map(|item| item.ancestry_roots.iter().copied())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    (evidence, ancestry_roots)
}

fn suppression_reason(
    suppressions: &[mneme_store::RetentionSuppression],
    target: mneme_core::RecordId,
) -> Option<String> {
    suppressions
        .iter()
        .find(|suppression| suppression.target == target)
        .map(|suppression| match suppression.mode {
            mneme_store::SuppressionMode::Forgotten => {
                "target was explicitly forgotten by retention policy".to_owned()
            }
            mneme_store::SuppressionMode::Withdrawn => {
                "target was withdrawn from support by retention policy".to_owned()
            }
        })
}

/// Derive a stable record identity from a seed.
///
/// The encoding is total for a SHA-256 hex digest, but the parse is still
/// propagated instead of asserted: an unreachable panic is still a panic path in
/// a long-lived UI process.
fn derived_record_id(seed: &str) -> Result<mneme_core::RecordId, UiError> {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    let prefix = digest.get(..32).ok_or_else(|| {
        UiError::State("derived identity digest is shorter than a record id".to_owned())
    })?;
    mneme_core::RecordId::from_hex(prefix).map_err(|message| UiError::State(message.to_owned()))
}

/// Derive a stable revision identity from a seed.
fn derived_revision_id(seed: &str) -> Result<mneme_core::RevisionId, UiError> {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    let suffix = digest.get(32..64).ok_or_else(|| {
        UiError::State("derived identity digest is shorter than a revision id".to_owned())
    })?;
    mneme_core::RevisionId::from_hex(suffix).map_err(|message| UiError::State(message.to_owned()))
}

fn proposal_error(error: mneme_memory::EvidenceError) -> UiError {
    match error {
        mneme_memory::EvidenceError::Store(mneme_store::Failure::StaleBase { .. }) => {
            UiError::Conflict(
                "proposal base revision is stale; reopen the proposal before deciding".to_owned(),
            )
        }
        other => other.into(),
    }
}

fn reference_target(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    match mneme_core::Reference::from_value(value, &mneme_core::Path::root()).ok()? {
        mneme_core::Reference::Local { target, .. }
        | mneme_core::Reference::Pinned { target, .. } => Some(target),
        mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => None,
    }
}

fn entity_property_controls(record: &mneme_core::RecordEnvelope) -> Vec<PropertyControl> {
    record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(key, value)| {
                    key.as_symbol().map(|name| {
                        PropertyControl::from_value(name.as_str().to_owned(), value.clone())
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn build_graph_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &GraphQuery,
) -> Result<GraphPage, UiError> {
    let (max_nodes, max_edges, max_depth) = graph_limits(query)?;
    let snapshot = workspace.snapshot()?;
    let root = snapshot
        .records
        .iter()
        .find(|record| record.record_id == query.root)
        .ok_or(mneme_doc::DocumentError::Missing(query.root))?;
    if root.scope != *scope {
        return Err(UiError::Denied);
    }
    if root.kind != mneme_core::RecordKind::Entity {
        return Err(UiError::State(
            "graph root is not an entity record".to_owned(),
        ));
    }
    let metadata = ViewMetadata::from_snapshot(&snapshot, scope);
    let entities = snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
        .map(|record| (record.record_id, record))
        .collect::<std::collections::BTreeMap<_, _>>();
    let indexes = graph_record_indexes(&snapshot, scope);
    let (relations, adjacency, ignored_non_entity_relations) =
        graph_relations(&snapshot, scope, &entities);
    let walk = walk_graph(GraphWalkOptions {
        root: root.record_id,
        relations: &relations,
        adjacency: &adjacency,
        max_nodes,
        max_edges,
        max_depth,
    });
    let mut nodes = graph_nodes(&walk, &entities, &indexes)?;
    nodes.sort_by_key(|node| node.canonical.to_hex());
    let mut edges = walk.edges.into_values().collect::<Vec<_>>();
    edges.sort_by_key(|edge| edge.canonical.to_hex());
    Ok(GraphPage {
        metadata,
        nodes,
        edges,
        max_nodes,
        max_edges,
        max_depth,
        coverage: GraphCoverage {
            node_limit_reached: walk.node_limit_reached,
            edge_limit_reached: walk.edge_limit_reached,
            depth_limit_reached: walk.depth_limit_reached,
            ignored_non_entity_relations,
        },
    })
}

fn graph_limits(query: &GraphQuery) -> Result<(usize, usize, usize), UiError> {
    if query.max_nodes == 0 {
        return Err(UiError::State(
            "graph node limit must be positive".to_owned(),
        ));
    }
    Ok((
        query.max_nodes.min(GRAPH_MAX_NODES),
        query.max_edges.min(GRAPH_MAX_EDGES),
        query.max_depth.min(GRAPH_MAX_DEPTH),
    ))
}

struct GraphRecordIndexes {
    documents_by_entity:
        std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
    assertions_by_subject:
        std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
    evidence_by_assertion:
        std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
}

type GraphRelation = (
    mneme_core::RecordEnvelope,
    mneme_core::RecordId,
    mneme_core::RecordId,
);
type GraphAdjacency = std::collections::BTreeMap<mneme_core::RecordId, Vec<usize>>;

struct GraphWalk {
    included: std::collections::BTreeSet<mneme_core::RecordId>,
    depths: std::collections::BTreeMap<mneme_core::RecordId, usize>,
    edges: std::collections::HashMap<mneme_core::RecordId, GraphEdge>,
    node_limit_reached: bool,
    edge_limit_reached: bool,
    depth_limit_reached: bool,
}

struct GraphWalkOptions<'a> {
    root: mneme_core::RecordId,
    relations: &'a [GraphRelation],
    adjacency: &'a GraphAdjacency,
    max_nodes: usize,
    max_edges: usize,
    max_depth: usize,
}

struct GraphVisitOptions<'a> {
    node: mneme_core::RecordId,
    depth: usize,
    index: usize,
    relations: &'a [GraphRelation],
    max_nodes: usize,
    max_edges: usize,
    max_depth: usize,
}

fn graph_record_indexes(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> GraphRecordIndexes {
    let mut indexes = GraphRecordIndexes {
        documents_by_entity: std::collections::BTreeMap::new(),
        assertions_by_subject: std::collections::BTreeMap::new(),
        evidence_by_assertion: std::collections::BTreeMap::new(),
    };
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope)
    {
        match record.kind {
            mneme_core::RecordKind::Document => {
                if let Ok(document) = mneme_doc::DocumentView::parse(record.clone())
                    && let Some(entity) = document.entity
                {
                    indexes
                        .documents_by_entity
                        .entry(entity)
                        .or_default()
                        .push(record.record_id);
                }
            }
            mneme_core::RecordKind::Assertion => {
                if let Some(subject) = record.payload.get("subject").and_then(reference_target) {
                    indexes
                        .assertions_by_subject
                        .entry(subject)
                        .or_default()
                        .push(record.record_id);
                }
            }
            mneme_core::RecordKind::Evidence => {
                if let Some(assertion) = record.payload.get("assertion").and_then(reference_target)
                {
                    indexes
                        .evidence_by_assertion
                        .entry(assertion)
                        .or_default()
                        .push(record.record_id);
                }
            }
            _ => {}
        }
    }
    indexes
}

fn graph_relations(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
) -> (Vec<GraphRelation>, GraphAdjacency, usize) {
    let mut relations = Vec::with_capacity(snapshot.records.len());
    let mut adjacency = GraphAdjacency::new();
    let mut ignored = 0;
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Relation)
    {
        let from = record.payload.get("from").and_then(reference_target);
        let to = record.payload.get("to").and_then(reference_target);
        let (Some(from), Some(to)) = (from, to) else {
            ignored += 1;
            continue;
        };
        if !entities.contains_key(&from) || !entities.contains_key(&to) {
            ignored += 1;
            continue;
        }
        let index = relations.len();
        relations.push((record.clone(), from, to));
        adjacency.entry(from).or_default().push(index);
        adjacency.entry(to).or_default().push(index);
    }
    (relations, adjacency, ignored)
}

fn walk_graph(options: GraphWalkOptions<'_>) -> GraphWalk {
    let GraphWalkOptions {
        root,
        relations,
        adjacency,
        max_nodes,
        max_edges,
        max_depth,
    } = options;
    let mut walk = GraphWalk {
        included: std::collections::BTreeSet::from([root]),
        depths: std::collections::BTreeMap::from([(root, 0usize)]),
        edges: std::collections::HashMap::with_capacity(max_edges),
        node_limit_reached: false,
        edge_limit_reached: false,
        depth_limit_reached: false,
    };
    let mut queue = std::collections::VecDeque::from([(root, 0usize)]);
    while let Some((node, depth)) = queue.pop_front() {
        let Some(indices) = adjacency.get(&node) else {
            continue;
        };
        for index in indices {
            visit_graph_relation(
                &mut walk,
                &mut queue,
                GraphVisitOptions {
                    node,
                    depth,
                    index: *index,
                    relations,
                    max_nodes,
                    max_edges,
                    max_depth,
                },
            );
        }
    }
    walk
}

fn visit_graph_relation(
    walk: &mut GraphWalk,
    queue: &mut std::collections::VecDeque<(mneme_core::RecordId, usize)>,
    options: GraphVisitOptions<'_>,
) {
    let GraphVisitOptions {
        node,
        depth,
        index,
        relations,
        max_nodes,
        max_edges,
        max_depth,
    } = options;
    let (relation, from, to) = &relations[index];
    if walk.edges.contains_key(&relation.record_id) {
        return;
    }
    let other = if *from == node { *to } else { *from };
    if walk.edges.len() >= max_edges {
        walk.edge_limit_reached = true;
        return;
    }
    if !walk.included.contains(&other) {
        if depth >= max_depth {
            walk.depth_limit_reached = true;
            return;
        }
        if walk.included.len() >= max_nodes {
            walk.node_limit_reached = true;
            return;
        }
        walk.included.insert(other);
        walk.depths.insert(other, depth + 1);
        queue.push_back((other, depth + 1));
    }
    add_graph_edge(walk, relation, *from, *to, max_edges);
}

fn add_graph_edge(
    walk: &mut GraphWalk,
    relation: &mneme_core::RecordEnvelope,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    max_edges: usize,
) {
    let relation_type = relation
        .payload
        .get("relation-type")
        .and_then(mneme_core::Value::as_symbol)
        .map_or("<untyped>", |symbol| symbol.as_str())
        .to_owned();
    let properties = relation
        .payload
        .get("properties")
        .cloned()
        .unwrap_or_else(|| mneme_core::Value::dictionary([]));
    if walk.edges.len() >= max_edges {
        walk.edge_limit_reached = true;
        return;
    }
    walk.edges.insert(
        relation.record_id,
        GraphEdge {
            projection: ProjectionId(format!("edge.{}", relation.record_id)),
            canonical: relation.record_id,
            from,
            to,
            provenance: GraphEdgeProvenance {
                relation: relation.record_id,
                revision: relation.revision_id,
                recorded: relation.recorded,
                scope: relation.scope.clone(),
                relation_type,
                properties,
                explanation: format!(
                    "canonical relation record {} at revision {}; this is available edge provenance, not a derived-rule claim",
                    relation.record_id, relation.revision_id
                ),
            },
        },
    );
}

fn graph_nodes(
    walk: &GraphWalk,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
    indexes: &GraphRecordIndexes,
) -> Result<Vec<GraphNode>, UiError> {
    walk.included
        .iter()
        .copied()
        .map(|id| {
            let record = entities
                .get(&id)
                .copied()
                .ok_or(mneme_doc::DocumentError::Missing(id))?;
            let assertions = indexes
                .assertions_by_subject
                .get(&id)
                .cloned()
                .unwrap_or_default();
            let evidence = assertions
                .iter()
                .flat_map(|assertion| {
                    indexes
                        .evidence_by_assertion
                        .get(assertion)
                        .cloned()
                        .unwrap_or_default()
                })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            Ok(GraphNode {
                projection: ProjectionId(format!("component.{}", id)),
                canonical: id,
                label: record
                    .payload
                    .get("label")
                    .and_then(mneme_core::Value::as_string)
                    .unwrap_or("<unlabelled>")
                    .to_owned(),
                depth: walk.depths.get(&id).copied().unwrap_or(0),
                properties: entity_property_controls(record),
                documents: indexes
                    .documents_by_entity
                    .get(&id)
                    .cloned()
                    .unwrap_or_default(),
                assertions,
                evidence,
            })
        })
        .collect()
}

fn source_snippets(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .take(8)
        .map(|(index, line)| {
            let bounded = line.chars().take(160).collect::<String>();
            let suffix = if line.chars().count() > 160 {
                "…"
            } else {
                ""
            };
            format!("line {}: {bounded}{suffix}", index + 1)
        })
        .collect()
}

fn diagnostics(source: &str) -> Vec<String> {
    let mut output = Vec::with_capacity(source.lines().count());
    if let Err(diagnostics) = mneme_doc::asciidoc::parse_header(source) {
        output.extend(diagnostics.into_iter().map(|diagnostic| {
            format!(
                "{}:{} {}: {}",
                diagnostic.line, diagnostic.column, diagnostic.code, diagnostic.message
            )
        }));
    }
    for include in mneme_doc::asciidoc::scan_includes(source) {
        if include.target.starts_with("http://") || include.target.starts_with("https://") {
            output.push(format!(
                "remote include is not permitted: {}",
                include.target
            ));
        }
    }
    output
}

impl DocumentState {
    fn refresh_diagnostics(&mut self) {
        self.diagnostics = diagnostics(
            self.draft
                .as_ref()
                .map_or(&self.source, |draft| &draft.source),
        );
    }
}

/// Compose a preview label without invoking HTML or a network fetch.
pub fn preview_label(state: &DocumentState) -> String {
    if let Some(reason) = &state.unavailable {
        return format!(
            "UNAVAILABLE · document {} · revision {} · generation {} · scope {} · schema {} · rules {} · index {}\n\n{reason}",
            state.document,
            state.revision,
            state.generation,
            state.scope,
            state.schema_version,
            state.rule_version,
            state.index_version
        );
    }
    let source = state
        .draft
        .as_ref()
        .map_or(state.source.as_str(), |draft| draft.source.as_str());
    let status = if state.draft.is_some() {
        "DRAFT"
    } else {
        "COMMITTED"
    };
    format!(
        "{status} · {} · revision {} · generation {} · scope {} · schema {} · rules {} · index {}\n\n{}",
        state.path,
        state.revision,
        state.generation,
        state.scope,
        state.schema_version,
        state.rule_version,
        state.index_version,
        source
    )
}

/// Render a property value using typed Preserves text, never coerced JSON.
pub fn property_text(value: &mneme_core::Value) -> String {
    mneme_core::text::render(value)
}

/// A label for a selection's identity domain.
pub fn selection_label(selection: &Selection) -> String {
    format!(
        "component {} → entity {} at {}",
        selection.projection.0, selection.canonical, selection.revision
    )
}

fn publication_label(publications: &[mneme_store::PublicationOutcome]) -> String {
    if publications.is_empty() {
        return "no external publication".to_owned();
    }
    publications
        .iter()
        .map(|publication| publication.state.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}
