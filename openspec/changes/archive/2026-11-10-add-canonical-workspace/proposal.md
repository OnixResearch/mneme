## Why

Mneme needs a single answer to what is committed when prose files, structured records, and derived indexes change at different times. Without a revision contract, an agent can reason over new metadata and old text, replay a mutation twice, or overwrite an external editor's changes. A filesystem and SQLite database cannot be treated as one atomic transaction by assertion.

## What Changes

- Introduce a serialized workspace command coordinator and immutable committed manifests.
- Capture exact authored source bytes and record revisions in a SQLite transaction ledger plus immutable content blobs.
- Define base-revision compare-and-swap, idempotent mutation retries, staged file publication, and crash recovery.
- Treat external file edits as import candidates and expose publication divergence explicitly.
- Require queries and projections to identify one committed snapshot and honor current authorization/erasure barriers.
- Define metadata ownership, document/entity binding validation, and recoverable storage failure behavior. This is a proposal, not implemented persistence.

## Capabilities

### New Capabilities

- `workspace-transactions`: Consistent committed workspace revisions and recoverable mutations across files, structured records, and rebuildable projections.

### Modified Capabilities

None. No baseline capabilities exist.

## Impact

Every future editor, CLI, MCP command, extractor, planner, and migration submits changes through the same validated command API. Indexes become derived consumers rather than independent writable authorities. Working files remain the user-editable prose surface; committed manifests define the exact snapshot available to reasoning.

## Dependencies

- Requires [typed records](../../archive/2026-11-10-add-preserves-record-model/proposal.md).
- Coordinates with [document authoring](../../archive/2026-11-10-add-asciidoc-documents/proposal.md), [retention](../2026-11-10-add-retention-and-retraction/proposal.md), and all query/index consumers.
- Shared architecture: [architecture](../../../../docs/architecture.md).
