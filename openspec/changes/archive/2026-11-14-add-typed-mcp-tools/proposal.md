# Add typed MCP operation tools

## Why

The shared agent API already validates typed operations, but MCP callers currently have to assemble the full tagged command envelope for every call. Operation-specific tools should make routine reads and explicit mutations discoverable without creating a second authorization or execution path.

## What Changes

- Advertise version-1 MCP wrappers for recall, explain, resume, proposal inspection, record, accept, revise, and forget.
- Strictly map ergonomic fields to one existing `ApiCommand` and execute it through `ApiService`; preserve the generic command and image tools.
- Preserve tagged record values, byte strings, sets, dictionary key types, symbols, strings, and exact integer text. Report unsupported versions and fields as structured diagnostics.
- Expose semantic only as a recall-mode selection backed by host configuration; do not accept model or worker configuration over MCP.
- Document local-session discovery and a synthetic stdio smoke workflow.

## Capabilities

### New Capabilities

- `typed-mcp-tools`: Versioned operation-specific local MCP entry points over the shared agent API.

### Modified Capabilities

- None. The typed tools add an MCP contract while retaining the shared API's existing behavior.

## Dependencies

- `add-agent-memory-api` owns command validation, authorization, lifecycle and result semantics.
- `add-preserves-record-model` owns the lossless tagged-value mapping.
- `add-image-attachments` owns the existing image tool that must remain available.
- `extract-headless-engine` identifies the current app/engine ownership boundary.
