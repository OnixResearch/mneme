# Metadata Projection Specification

## Purpose

Provide an indexed, transactionally consistent SQLite metadata projection over committed entities, relations, and documents alongside bounded store queries, single-record lookup, and read-only CLI inspection commands.

## ADDED Requirements

### Requirement: Transactional metadata projection and recovery
The store SHALL maintain `entities`, `relations`, and `documents` tables inside the workspace commit, retention-forget, and restore-ledger transactions, SHALL migrate pre-projection ledgers in place on open, and SHALL deterministically rebuild the projection from verified ledger records during `recover`.

#### Scenario: Projection matches full ledger scan across commits and replacements
- **WHEN** entities, relations, and documents are committed, replaced, or forgotten
- **THEN** querying the projection tables SHALL return the exact current metadata derived from `snapshot`

#### Scenario: Existing workspace migrates on open and recovers after corruption
- **WHEN** an existing workspace without projection tables is opened, or projection rows are corrupted and `recover` runs
- **THEN** the store SHALL populate and restore the projection tables from verified on-disk record blobs

### Requirement: Indexed external-id lookup and bounded paging
The store SHALL index entity `external_id`, `scope`, and `entity_type`, relation endpoints, and document scopes so queries execute in O(log N) without scanning raw blobs, and SHALL enforce bounded cursor paging (`1..=1000`).

#### Scenario: Lookup by external-id uses index and bounded cursor paging
- **WHEN** a caller queries entities by `--external-id` or pages through results with `--limit` and `--after`
- **THEN** the store SHALL resolve the entity via the index without scanning blobs and refuse limits outside `1..=1000`

### Requirement: Single-record lookup and read-only CLI
The store SHALL expose single-record verification via `current_record` without reading unrelated blobs, and the CLI SHALL expose `mneme document list`, `mneme entity find`, and `mneme record show` outputting JSON (with `record show` emitting decoded tagged JSON) while failing closed under restore suppression.

#### Scenario: CLI read commands inspect records without scanning unrelated blobs
- **WHEN** a caller runs `mneme document list`, `mneme entity find`, or `mneme record show`
- **THEN** each command SHALL emit valid JSON backed by the projection or targeted blob lookup and fail closed if the workspace awaits a restore suppression ledger
