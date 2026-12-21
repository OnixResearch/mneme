//! Shared query and inspection bounds.

/// The maximum number of rows returned by one table query.
pub const TABLE_MAX_LIMIT: usize = 50;
/// The default table page size.
pub const TABLE_DEFAULT_LIMIT: usize = 10;
/// The maximum accepted filter length, counted in Unicode scalar values.
pub const TABLE_MAX_FILTER_CHARS: usize = 128;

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

/// Bound on explanation nodes and exact excerpt bytes returned to the UI.
pub const INSPECTOR_MAX_NODES: usize = 32;
pub const INSPECTOR_MAX_EXCERPT_BYTES: usize = 2048;

/// Number of superseded recall outcomes retained for audit/display.
pub const RECALL_SUPERSEDED_LIMIT: usize = 8;
