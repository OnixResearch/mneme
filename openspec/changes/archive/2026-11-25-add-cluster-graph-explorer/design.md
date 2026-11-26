# Design: Interactive Graph & Cluster Explorer Pane

## Bounded Projection Queries

- `build_cluster_graph` reads `entities` and `relations` via `Workspace::query_entities` and `Workspace::query_relations` (indexed by `scope`, `from_id`, `to_id`, `relation_type`), avoiding `Workspace::snapshot()`.
- Node and edge caps (`CLUSTER_DEFAULT_NODES = 60` / `CLUSTER_MAX_NODES = 200`, `CLUSTER_DEFAULT_EDGES = 120` / `CLUSTER_MAX_EDGES = 400`, `CLUSTER_DEFAULT_DEPTH = 2` / `CLUSTER_MAX_DEPTH = 6`) are enforced before targeted `Workspace::current_record` blob reads.
- `ClusterGraph.coverage` and `coverage_label()` explicitly state node/edge/depth cap status and that omitted nodes or edges are not evidence of absence.

## Epistemic Distinction & Review

- `classify_relation_status` treats `status = proposed` (or inherently proposed types `lexically_similar`, `analogical_bridge`, `retest_candidate`, `unblocked_retest_candidate` without explicit `status = accepted`) as `Proposed`, `status = rejected|retracted` as `Rejected`, and remaining relations as `Accepted`.
- Viewing or inspecting a `Proposed` edge only calls read-only `current_record` and retained `SourceRevision` span slicing; it never mutates or promotes the relation.
- `decide_cluster_edge` verifies base `ViewMetadata` (`revision`, `generation`) and `expected_revision`, refusing stale requests with `UiError::Conflict`, and commits a successor `Relation` revision with `predecessor`, updated `status`, `decided-by`, optional `decision-rationale`, and optional `blocker-id`.
