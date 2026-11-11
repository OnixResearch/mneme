# Add the agent memory API

## Why

Agents need durable evidence, useful recall, and resumable work without bypassing workspace validation or confusing plans with completed actions. A shared command/query surface also prevents the CLI, local MCP adapter, and workspace UI from acquiring incompatible mutation or authorization rules.

## What Changes

- Define one Rust command/query API covering record, recall, explain, revise, resume, forget, and proposed changes.
- Deliver the CLI first, then expose the same operations through a local stdio MCP adapter.
- Carry scope, workspace revision, current authorization/erasure generation, schema/rule/index versions, execution status, coverage, and provenance through query responses.
- Require coordinator-backed idempotency and compare-and-swap revisions for mutations.
- Assemble bounded context with evidence references, explicit uncertainty, and task checkpoints that separate intended actions from observed outcomes.
- Reuse the typed-records versioned tagged JSON mapping for MCP without introducing a second Preserves conversion.

## Capabilities

### New Capabilities

- `agent-memory-api`: A validated, scoped local command/query interface for durable agent memory and proposed changes.

### Modified Capabilities

None. This is an initial proposal; no runtime API exists yet.

## Impact

The Rust core will expose transport-neutral command handlers and structured results. The CLI and stdio MCP adapters perform framing and transport conversion, not independent database writes or inference. Integration work will connect evidence, retrieval, retention, and workspace transactions. This proposal does not add a remotely accessible service or execute agent plans.

## Dependencies

- [Evidence memory](../../archive/2026-11-10-add-evidence-memory/proposal.md) supplies episodes, assertions, evidence, and checkpoints.
- [Memory retrieval](../../archive/2026-11-10-add-hybrid-recall/proposal.md) supplies bounded, revisioned recall; the lexical path enables the first vertical slice.
- [Memory retention](../../archive/2026-11-10-add-retention-and-retraction/proposal.md) supplies forget operations, receipts, and replay suppression.
- [Typed records](../../archive/2026-11-10-add-preserves-record-model/proposal.md) owns schema versions and the tagged JSON mapping.
- [Workspace transactions](../../archive/2026-11-10-add-canonical-workspace/proposal.md) owns mutations, idempotency, and conflict handling.
- [Memory evaluation](../2026-11-11-add-memory-evaluation/proposal.md) can add adapter tests incrementally without blocking API design on an implemented benchmark suite.
- [Reuse assessment](../../../../docs/reuse.md) guides compatibility review of memory-ir contracts and query/store policies before implementing overlapping API behavior; it creates no mandatory upstream dependency or permission to copy code.
