# Add the workspace interface

## Why

People need to inspect, edit, and challenge the same knowledge that agents use. A source editor alone hides structured relationships and provenance; a generated graph alone hides the source and its uncertainty. The first interface must make editing authority, committed revisions, incomplete results, and evidence visible without promising a lossless block editor.

## What Changes

- Use the selected brittonr/rats Ratcore and native Iced components for the Rust desktop shell.
- Add a local source editor and sanitized preview with separate draft and committed states.
- Add typed entity property forms, bounded table and graph views, and evidence/explanation panels.
- Route writes through the shared validated API with recoverable drafts, idempotency keys, and visible conflicts.
- Show pinned revisions, query coverage, current authorization/erasure generations, and execution status across views.
- Add progressive proposal review and task checkpoint views that distinguish intended work from verified outcomes.
- Provide keyboard-accessible navigation and textual status cues for claim state, stale data, and partial results.

## Capabilities

### New Capabilities

- `workspace-interface`: A local source-first workspace for editing entities and inspecting revisioned tables, graphs, evidence, proposals, and task state.

### Modified Capabilities

None. This is an initial interface proposal; no UI implementation is claimed.

## Impact

The application will need a local window, UI state management, source editing and preview components, typed forms, and adapters to the common Rust command/query API. The UI owns presentation and drafts, not a separate metadata database. Table, graph, proposal, and task panels can arrive after the basic editor; absent optional engines do not block document use.

## Dependencies

- [Document authoring](../archive/2026-11-10-add-asciidoc-documents/proposal.md) supplies exact source editing, binding, includes, safe preview, and diagnostics.
- [Datalog views](../archive/2026-11-10-add-datalog-views/proposal.md) supplies relational and derived views as they become available.
- [Memory retrieval](../archive/2026-11-10-add-hybrid-recall/proposal.md) supplies bounded scoped search and query envelopes.
- [Workspace transactions](../archive/2026-11-10-add-canonical-workspace/proposal.md) supplies conflicts and commit receipts.
- [Evidence memory](../archive/2026-11-10-add-evidence-memory/proposal.md) and [agent memory API](../archive/2026-11-10-add-agent-memory-api/proposal.md) enable later evidence, proposal, and task views; they do not block the first source-editing slice.
