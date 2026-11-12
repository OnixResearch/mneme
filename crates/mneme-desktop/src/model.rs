//! Application-owned workspace state: drafts, canonical reads, and typed intents.
// test/fixture code fails by panic, not a production path

use serde::{Deserialize, Serialize};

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
#[derive(Clone, Debug)]
pub struct RecallRunner {
    workspace_root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
}

impl RecallRunner {
    pub fn recall(
        &self,
        query: &str,
        max_time_ms: u128,
        cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<mneme_recall::Response, UiError> {
        let mut workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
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

    fn from_snapshot(snapshot: &mneme_store::Snapshot, scope: &mneme_core::ScopeId) -> Self {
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

/// A persisted draft; canonical workspace records are never stored here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StoredDraft {
    document: String,
    path: String,
    title: Option<String>,
    base_revision: String,
    source: String,
    idempotency_key: String,
}

/// UI-owned draft persistence below the workspace's `.mneme-ui` directory.
#[derive(Clone, Debug)]
pub struct DraftStore {
    root: std::path::PathBuf,
}

impl DraftStore {
    pub fn new(workspace_root: impl AsRef<std::path::Path>) -> Self {
        DraftStore {
            root: workspace_root.as_ref().join(".mneme-ui").join("drafts"),
        }
    }

    fn path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(format!("{}.json", document))
    }

    pub fn save(&self, draft: &Draft) -> Result<(), UiError> {
        std::fs::create_dir_all(&self.root).map_err(io_error)?;
        let stored = StoredDraft {
            document: draft.document.to_hex(),
            path: draft.path.clone(),
            title: draft.title.clone(),
            base_revision: draft.base_revision.to_hex(),
            source: draft.source.clone(),
            idempotency_key: draft.idempotency_key.clone(),
        };
        let path = self.path(draft.document);
        let temp = path.with_extension("tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(&stored)?).map_err(io_error)?;
        std::fs::rename(temp, path).map_err(io_error)
    }

    pub fn load(&self, document: mneme_core::RecordId) -> Result<Option<Draft>, UiError> {
        let path = self.path(document);
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(error)),
        };
        let stored: StoredDraft = serde_json::from_slice(&bytes)?;
        Ok(Some(Draft {
            document: mneme_core::RecordId::from_hex(&stored.document)
                .map_err(|message| UiError::State(message.to_owned()))?,
            path: stored.path,
            title: stored.title,
            base_revision: mneme_core::WorkspaceRevisionId::from_hex(&stored.base_revision)
                .map_err(|message| UiError::State(message.to_owned()))?,
            source: stored.source,
            idempotency_key: stored.idempotency_key,
        }))
    }

    pub fn remove(&self, document: mneme_core::RecordId) -> Result<(), UiError> {
        match std::fs::remove_file(self.path(document)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error(error)),
        }
    }
}

/// A recoverable unsaved source draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub document: mneme_core::RecordId,
    pub path: String,
    pub title: Option<String>,
    pub base_revision: mneme_core::WorkspaceRevisionId,
    pub source: String,
    pub idempotency_key: String,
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

/// A local application controller over one workspace and one document.
pub struct WorkspaceController {
    workspace_root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    document: mneme_core::RecordId,
    state: DocumentState,
    drafts: DraftStore,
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
        let root = workspace_root.as_ref().to_path_buf();
        let mut workspace = mneme_store::Workspace::open(&root, config)?;
        let loaded = load_document(&mut workspace, document, &scope)?;
        let drafts = DraftStore::new(&root);
        let draft = drafts.load(document)?;
        let cached_snippets = source_snippets(
            draft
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
            draft,
            diagnostics: diagnostics(&loaded.source),
            status: "ready".to_owned(),
            publication: "not-applicable".to_owned(),
        };
        state.refresh_diagnostics();
        Ok(WorkspaceController {
            workspace_root: root,
            actor: actor.into(),
            scope,
            document,
            state,
            drafts,
        })
    }

    pub fn state(&self) -> &DocumentState {
        &self.state
    }

    /// A cloneable runner for an off-thread recall query.
    pub fn recall_runner(&self) -> RecallRunner {
        RecallRunner {
            workspace_root: self.workspace_root.clone(),
            actor: self.actor.clone(),
            scope: self.scope.clone(),
        }
    }

    /// Read metadata for a fresh view of the current workspace revision.
    pub fn view_metadata(&self) -> Result<ViewMetadata, UiError> {
        let workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        ViewMetadata::capture(&workspace, &self.scope)
    }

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

    /// Set or replace the local draft. The base revision is preserved until a
    /// successful save or an explicit refresh.
    pub fn set_draft(&mut self, source: impl Into<String>) -> Result<(), UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let source = source.into();
        let base_revision = self
            .state
            .draft
            .as_ref()
            .map(|draft| draft.base_revision)
            .unwrap_or(self.state.revision);
        let digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
        let key = format!("ui-save-{}-{}", self.document, digest.to_hex());
        let draft = Draft {
            document: self.document,
            path: self.state.path.clone(),
            title: Some(self.state.title.clone()),
            base_revision,
            source: source.clone(),
            idempotency_key: key,
        };
        self.drafts.save(&draft)?;
        self.state.draft = Some(draft);
        self.state.diagnostics = diagnostics(&source);
        self.state.cached_snippets = source_snippets(&source);
        self.state.status = "draft".to_owned();
        Ok(())
    }

    /// Apply one typed UI intent. The adapter resolves canonical IDs and
    /// revalidates revision/generation before any effect.
    pub fn apply(&mut self, intent: UiIntent) -> Result<Option<UiOutcome>, UiError> {
        match intent {
            UiIntent::SaveDraft => self.save_draft().map(Some),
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
    pub fn refresh(&mut self) -> Result<(), UiError> {
        let mut workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let revision = workspace.current_revision()?;
        let generation = workspace.eligibility_generation()?;
        self.state.cached_rows.clear();
        self.state.cached_snippets.clear();
        let loaded = load_document(&mut workspace, self.document, &self.scope);
        match loaded {
            Ok(loaded) => {
                self.state.path = loaded.path;
                self.state.title = loaded.title;
                self.state.entity = loaded.entity;
                self.state.source = loaded.source;
                self.state.revision = loaded.revision;
                self.state.generation = loaded.generation;
                self.state.scope = self.scope.clone();
                self.state.schema_version = mneme_core::wire::PRODUCTION_SCHEMA_VERSION;
                self.state.rule_version = VIEW_RULE_VERSION.to_owned();
                self.state.index_version = VIEW_INDEX_VERSION.to_owned();
                self.state.cached_rows = loaded.rows;
                self.state.cached_snippets = source_snippets(
                    self.state
                        .draft
                        .as_ref()
                        .map_or(self.state.source.as_str(), |draft| draft.source.as_str()),
                );
                self.state.unavailable = None;
                if self.state.draft.is_none() {
                    self.state.diagnostics = diagnostics(&self.state.source);
                    self.state.status = "ready".to_owned();
                } else {
                    self.state.status = "draft (base revision changed)".to_owned();
                }
                Ok(())
            }
            Err(error) => {
                self.state.path = "<unavailable>".to_owned();
                self.state.title = "Unavailable".to_owned();
                self.state.entity = None;
                self.state.source.clear();
                self.state.diagnostics.clear();
                self.state.cached_rows.clear();
                self.state.cached_snippets.clear();
                self.state.revision = revision;
                self.state.generation = generation;
                self.state.scope = self.scope.clone();
                self.state.schema_version = mneme_core::wire::PRODUCTION_SCHEMA_VERSION;
                self.state.rule_version = VIEW_RULE_VERSION.to_owned();
                self.state.index_version = VIEW_INDEX_VERSION.to_owned();
                self.state.unavailable = Some(
                    "content is unavailable under current access and erasure policy".to_owned(),
                );
                self.state.status = "unavailable".to_owned();
                Err(error)
            }
        }
    }

    /// Save the current draft through the document coordinator. The draft is
    /// retained on any validation, conflict, or publication-race failure.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn save_draft(&mut self) -> Result<UiOutcome, UiError> {
        let draft = self.draft_for_save()?;
        let mut workspace = open_workspace(&self.workspace_root)?;
        let generation = workspace.eligibility_generation()?;
        if generation != self.state.generation {
            self.refresh()?;
            return Err(UiError::Conflict(
                "erasure/authorization generation changed; draft retained".to_owned(),
            ));
        }
        verify_working_draft(&self.workspace_root, &self.state.source, &draft)?;
        mneme_store::payload::publish_working_file(
            &self.workspace_root,
            &draft.path,
            draft.source.as_bytes(),
        )
        .map_err(|error| UiError::Io(error.to_string()))?;
        let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
        let result = mneme_doc::Documents::new(&mut workspace).import_working_file(request);
        match result {
            Ok(revision) => self.complete_draft_save(
                &workspace,
                &draft,
                UiOutcome {
                    revision: workspace.current_revision()?,
                    generation: workspace.eligibility_generation()?,
                    status: "committed".to_owned(),
                    publication: publication_label(&revision.publications),
                },
            ),
            Err(error) => self.recover_draft_save(&workspace, &draft, error),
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

    fn complete_draft_save(
        &mut self,
        workspace: &mneme_store::Workspace,
        draft: &Draft,
        outcome: UiOutcome,
    ) -> Result<UiOutcome, UiError> {
        self.state.source = draft.source.clone();
        self.state.revision = outcome.revision;
        self.state.generation = outcome.generation;
        self.state.draft = None;
        self.state.status = outcome.status.clone();
        self.state.publication = outcome.publication.clone();
        self.drafts.remove(self.document)?;
        self.state.diagnostics = diagnostics(&self.state.source);
        self.cache_committed_view(workspace);
        Ok(outcome)
    }

    fn recover_draft_save(
        &mut self,
        workspace: &mneme_store::Workspace,
        draft: &Draft,
        error: mneme_doc::DocumentError,
    ) -> Result<UiOutcome, UiError> {
        if let Some(committed) =
            workspace.command_outcome_by_key(&self.actor, &self.scope, &draft.idempotency_key)?
        {
            let is_pending = committed.publications.iter().any(|publication| {
                matches!(
                    publication.state,
                    mneme_store::PublicationState::Pending | mneme_store::PublicationState::Failed
                )
            });
            let outcome = UiOutcome {
                revision: committed.revision,
                generation: workspace.eligibility_generation()?,
                status: if is_pending {
                    "committed; publication pending".to_owned()
                } else {
                    "committed".to_owned()
                },
                publication: publication_label(&committed.publications),
            };
            return self.complete_draft_save(workspace, draft, outcome);
        }
        self.state.status = format!("save failed: {error}");
        Err(error.into())
    }

    /// Commit one typed entity property, preserving document source bytes.
    pub fn edit_property(
        &mut self,
        selection: &Selection,
        name: &str,
        value: mneme_core::Value,
    ) -> Result<UiOutcome, UiError> {
        self.revalidate_selection(selection)?;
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
        let before = self.state.source.clone();
        let mut workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let current = workspace.current_revision()?;
        let key = format!("ui-property-{}-{}-{}", self.document, name, current);
        let revision = mneme_doc::Documents::new(&mut workspace).edit_entity_property(
            mneme_doc::EntityPropertyEditRequest {
                actor: &self.actor,
                scope: &self.scope,
                base_revision: current,
                idempotency_key: &key,
                entity_id: entity,
                property: name,
                value: Some(value),
            },
        )?;
        let after = mneme_doc::Documents::new(&mut workspace).source_bytes(self.document)?;
        if after != before.as_bytes() {
            return Err(UiError::State(
                "property edit changed document source bytes".to_owned(),
            ));
        }
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision;
        self.state.generation = generation;
        self.state.status = format!("property {name} committed");
        self.cache_committed_view(&workspace);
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
        let mut workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let current = workspace.current_revision()?;
        let key = format!("ui-binding-{}-{}", self.document, current);
        let request = mneme_doc::ImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: current,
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
                publish: false,
            })?;
        let generation = workspace.eligibility_generation()?;
        let source = mneme_doc::Documents::new(&mut workspace).source_bytes(self.document)?;
        self.state.entity = entity;
        self.state.source = String::from_utf8(source)
            .map_err(|_| UiError::State("document source is not UTF-8".to_owned()))?;
        self.state.revision = revision.workspace_revision;
        self.state.generation = generation;
        self.state.status = "binding committed".to_owned();
        self.cache_committed_view(&workspace);
        Ok(UiOutcome {
            revision: revision.workspace_revision,
            generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// Build the Rats-facing projection. Projection IDs are separate values
    /// from canonical IDs even when their text happens to match.
    pub fn projection(&self) -> Result<WorkspaceProjection, UiError> {
        let workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let revision = workspace.current_revision()?;
        let generation = workspace.eligibility_generation()?;
        let snapshot = workspace.snapshot()?;
        Ok(WorkspaceProjection {
            revision,
            generation,
            scope: self.scope.clone(),
            schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
            rule_version: VIEW_RULE_VERSION.to_owned(),
            index_version: VIEW_INDEX_VERSION.to_owned(),
            entities: project_entities(&snapshot, &self.scope),
        })
    }

    /// Read one bounded table page from the current authorized snapshot.
    pub fn table(&self, query: &TableQuery) -> Result<TablePage, UiError> {
        let workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        build_table_page(&workspace, &self.scope, query)
    }

    /// Read one bounded entity graph from the current authorized snapshot.
    pub fn graph(&self, query: &GraphQuery) -> Result<GraphPage, UiError> {
        let workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        build_graph_page(&workspace, &self.scope, query)
    }

    /// Inspect one claim with bounded evidence, time, ancestry, and derivation
    /// details. A forgotten or missing target remains explicit.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn claim_inspector(&self, claim: mneme_core::RecordId) -> Result<ClaimInspector, UiError> {
        let mut workspace = open_workspace(&self.workspace_root)?;
        let metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        let suppressions = workspace.active_suppressions()?;
        let memory = mneme_memory::Engine::new(&mut workspace);
        let view = memory.view()?;
        inspect_claim_view(&view, claim, &self.scope, metadata, &suppressions)
    }

    /// Inspect the claim reached by one evidence record.
    pub fn evidence_inspector(
        &self,
        evidence_id: mneme_core::RecordId,
    ) -> Result<ClaimInspector, UiError> {
        let mut workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        let suppressions = workspace.active_suppressions()?;
        let view = mneme_memory::Engine::new(&mut workspace).view()?;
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
        let mut workspace = open_workspace(&self.workspace_root)?;
        let current_metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        if current_metadata.revision != metadata.revision
            || current_metadata.generation != metadata.generation
        {
            return Err(UiError::Conflict(
                "proposal base revision or erasure generation is stale; reopen the proposal"
                    .to_owned(),
            ));
        }
        let mut memory = mneme_memory::Engine::new(&mut workspace);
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
        });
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
        self.cache_committed_view(&workspace);
        Ok(UiOutcome {
            revision: outcome.revision,
            generation: outcome.eligibility_generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// List checkpoint records available in the current authorized snapshot.
    pub fn checkpoints(&self) -> Result<Vec<CheckpointSummary>, UiError> {
        let workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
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
        let mut workspace = open_workspace(&self.workspace_root)?;
        let metadata = ViewMetadata::capture(&workspace, &self.scope)?;
        let memory = mneme_memory::Engine::new(&mut workspace);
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
        let mut workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let base = workspace.current_revision()?;
        let key = format!("ui-table-{}-{}-{}", mapping.entity, mapping.property, base);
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
        self.cache_committed_view(&workspace);
        Ok(UiOutcome {
            revision,
            generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    fn cache_committed_view(&mut self, workspace: &mneme_store::Workspace) {
        if let Ok(snapshot) = workspace.snapshot() {
            self.state.cached_rows = project_entities(&snapshot, &self.scope);
        }
        self.state.cached_snippets = source_snippets(&self.state.source);
        self.state.schema_version = mneme_core::wire::PRODUCTION_SCHEMA_VERSION;
        self.state.rule_version = VIEW_RULE_VERSION.to_owned();
        self.state.index_version = VIEW_INDEX_VERSION.to_owned();
        self.state.unavailable = None;
    }

    fn revalidate_selection(&mut self, selection: &Selection) -> Result<(), UiError> {
        let workspace = mneme_store::Workspace::open(
            &self.workspace_root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let revision = workspace.current_revision()?;
        let generation = workspace.eligibility_generation()?;
        if selection.revision != revision || selection.generation != generation {
            self.refresh()?;
            return Err(UiError::Conflict(
                "selection is from a stale revision or erasure generation".to_owned(),
            ));
        }
        let projection = self.projection()?;
        if !projection.entities.iter().any(|entity| {
            entity.canonical == selection.canonical && entity.projection == selection.projection
        }) {
            return Err(UiError::Denied);
        }
        self.state.revision = revision;
        self.state.generation = generation;
        Ok(())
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
        ordering: OrderingCoverage::LoadedPage,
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

fn open_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, UiError> {
    Ok(mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )?)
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

fn proposal_decision_batch(options: ProposalDecisionOptions<'_>) -> mneme_memory::Batch {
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
    let decision_id = derived_record_id(&format!("proposal-decision:{seed}"));
    let decision_revision = derived_revision_id(&format!("proposal-decision-rev:{seed}"));
    let revised_revision = derived_revision_id(&format!("proposal-revised-rev:{seed}"));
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
    mneme_memory::Batch {
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key: format!("ui-proposal-{action}-{claim}-{}", metadata.revision),
        records: vec![decision, revised],
        source_blobs: Vec::new(),
        publications: Vec::new(),
    }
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

#[allow(unknown_lints, no_unwrap)] // lint boundary documented at the implementation
fn derived_record_id(seed: &str) -> mneme_core::RecordId {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    mneme_core::RecordId::from_hex(&digest[..32]).expect("SHA-256 hex prefix is a record id")
}

#[allow(unknown_lints, no_unwrap)] // lint boundary documented at the implementation
fn derived_revision_id(seed: &str) -> mneme_core::RevisionId {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    mneme_core::RevisionId::from_hex(&digest[32..64]).expect("SHA-256 hex suffix is a revision id")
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
