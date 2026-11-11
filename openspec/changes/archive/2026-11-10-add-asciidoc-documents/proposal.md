# Add AsciiDoc documents

## Why

Mneme needs prose that people can edit with ordinary tools while entities and evidence retain stable identity. Treating a rendered document or parser AST as the authoritative editable form would lose source details and blur the ownership of entity metadata. This change defines source editing, document binding, evidence locations, and bounded local preview before a block editor is considered.

## What Changes

- Introduce versioned AsciiDoc source documents with stable document IDs and an optional literal `entity-id` binding to structured entity records.
- Import external edits as candidates and commit exact source bytes through the workspace coordinator.
- Preserve source-body bytes when editing structured metadata; identify deliberate source edits explicitly.
- Resolve local includes against an allowed, revisioned dependency set and render a sanitized preview under a versioned configuration.
- Record evidence spans against exact retained document revisions and distinguish source assertions from generated displays and extraction proposals.

## Capabilities

### New Capabilities

- `document-authoring`: Source-first AsciiDoc editing, entity binding, revisioned includes, safe preview, and evidence locations.

### Modified Capabilities

None. This is an initial proposal; no baseline implementation or specification exists.

## Impact

The Rust core will need document import, validation, source-location, dependency, and rendering adapters. The workspace coordinator owns publication and recovery; this capability does not introduce a second commit mechanism. The UI and agent API consume document commands and diagnostics. No runtime implementation or parser selection is delivered by this proposal.

## Dependencies

- [Typed records](../../archive/2026-11-10-add-preserves-record-model/proposal.md) supplies stable IDs, versioned references, and schema validation.
- [Workspace transactions](../../archive/2026-11-10-add-canonical-workspace/proposal.md) supplies revision manifests, source blobs, compare-and-swap commits, and crash recovery.

These are the runtime prerequisites; [the dependency plan](../../../../docs/plan.json) is authoritative.

### Downstream integration, not prerequisites

- [Evidence memory](../../archive/2026-11-10-add-evidence-memory/proposal.md) can consume document evidence once available; it does not block saving and previewing an ordinary document.
- [Workspace interface](../2026-11-11-add-workspace-ui/proposal.md) consumes document commands for its source editor and preview. Document authoring does not depend on the UI, so this relationship creates no dependency cycle.
