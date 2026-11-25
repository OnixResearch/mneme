# Add interactive graph & cluster explorer pane to mneme-desktop

## Why

Large vaults imported with entities, citations, lexical cliques, and Datalog bridge/retest proposals need an interactive visual explorer in `mneme-desktop` that avoids O(N) full-snapshot scans, keeps `proposed` edges visually distinct from `accepted` relations, and supports inline provenance inspection and explicit Accept/Reject review with optional `BlockerId` (#108).

## What Changes

- Add `mneme_desktop::model::cluster` backed by `mneme_store`'s SQLite metadata projection (`query_entities`, `query_relations`, `current_record`) with bounded neighborhood (`Neighborhood`), cluster/clique (`Clusters`), and proposal review (`Proposals`) modes, filtering/search, deterministic component/type/relation grouping, and deterministic seeded force+cluster layout.
- Add `mneme_desktop::notes::cluster::Canvas` rendering `accepted` edges as solid lines and `proposed` edges as dashed lines with pan/zoom and node+edge click/hover hit-testing.
- Add `shell::desktop::cluster` integrating the explorer pane (`Graph` -> `Clusters & Entities`, `Alt+9`, command palette, Memory pane shortcut) with side provenance inspector (`source-revision`, retained verbatim span excerpt, `cosine`, `shared-terms`, Datalog `supports`), jump-to-document, and explicit Accept / Reject (with optional `BlockerId`) commits.

## Capabilities

### New Capabilities

- `cluster-graph-explorer`: bounded SQLite-backed interactive graph & cluster explorer pane with epistemic distinction and inline proposal review.

### Modified Capabilities

None. Prerequisites `add-metadata-projection` (`metadata-projection`) and `add-graph-filters` (`graph-filters`) retain their existing contracts.
