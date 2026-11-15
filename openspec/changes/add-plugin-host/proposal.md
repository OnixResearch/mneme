# Add a sandboxed plugin host

## Why

Obsidian, Logseq and Notion grow through plugins and integrations; Mneme can
be driven from its CLI, agent API and MCP server but cannot be extended inside
the window ([#40](https://github.com/OnixResearch/mneme/issues/40)). This
proposal sets the security model before any plugin runs; it is registered as
an optional proposal in [experiments.json](../../../docs/experiments.json).

## What Changes

- Plugins are WebAssembly components with a declared manifest: name, version,
  digest, and the capabilities they request.
- Capabilities are narrow and read through the same scope and eligibility
  checks as every other reader: read committed notes of granted scopes, propose
  changes, add palette commands, add a view layout, and add an importer.
- A plugin never writes storage or files: what it would change arrives as a
  proposal in the Inbox or as an import report the reader confirms.
- Each call runs with fuel, memory and time limits, no network, no clock beyond
  a granted one, and no file access; the reader grants capabilities per vault
  and can revoke them.

## Capabilities

### New Capabilities

- `plugin-host`: sandboxed plugins with explicit capabilities.

### Modified Capabilities

None until implemented.

## Impact

When implemented: a WebAssembly runtime dependency, a host interface,
manifest and grant storage in the vault's settings, palette and view
extension points, and Inbox provenance for plugin proposals. The decision
kernel and storage boundaries are unchanged: plugins only read and propose.

## Dependencies

- [add-agent-memory-api](../archive/2026-11-10-add-agent-memory-api/proposal.md)
  supplies the proposal path plugins write through.
- [add-workspace-ui](../archive/2026-11-11-add-workspace-ui/proposal.md)
  supplies the Inbox review.
