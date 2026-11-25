# cluster-graph-explorer Specification

## Purpose

Provide an interactive graph and cluster explorer pane in `mneme-desktop` backed by the SQLite metadata projection (`entities`, `relations`, `documents`) with epistemic visual distinction, bounded neighborhood/cluster loading, provenance inspection, and explicit review controls for `proposed` edges.

## Requirements

### Requirement: Bounded SQLite-backed graph and cluster explorer
`mneme-desktop` SHALL expose a graph and cluster explorer pane toggleable from the shell (`Graph` -> `Clusters & Entities` / `Alt+9`) that queries `entities`, `relations`, and `documents` through the SQLite metadata projection and targeted single-record lookups (`current_record`) with explicit node, edge, and depth bounds and deterministic seeded cluster/force layout.

#### Scenario: Large vaults stay bounded and deterministic
- **WHEN** the user opens the cluster explorer on a vault containing thousands of records
- **THEN** neighborhood and cluster queries load only bounded subgraphs via indexed SQLite lookups without scanning unrelated record blobs and produce deterministic layouts

### Requirement: Epistemic distinction and non-promotion of proposed edges
The explorer SHALL render `accepted` / deterministic relations as solid lines and `proposed` relations (`lexically_similar`, `analogical_bridge`, `retest_candidate`, or `status = proposed`) as dashed lines, and viewing or inspecting a `proposed` edge SHALL NOT promote it.

#### Scenario: Proposed edges remain distinct and unpromoted on inspection
- **WHEN** the user views or clicks a `proposed` edge in the graph
- **THEN** the canvas draws it dashed, the side inspector displays available provenance (`source-revision`, verbatim span excerpt, `cosine`/`shared-terms`, or Datalog `supports`), and the relation remains `proposed`

### Requirement: Explicit Accept and Reject review with optional BlockerId
Clicking a `proposed` edge SHALL allow committing an explicit Accept or Reject decision (with optional rationale and optional `BlockerId` on rejection) against the inspected revision and erasure generation, failing closed on stale state and supporting jump-to-document navigation.

#### Scenario: Accepting or rejecting updates the relation revision explicitly
- **WHEN** the user inspects a `proposed` edge and commits Accept or Reject (with optional `BlockerId`)
- **THEN** the workspace commits a new revision of that relation with `status = accepted` or `status = rejected` (and `blocker-id` when supplied) while preserving original provenance
