# Design: add-plugin-host

## Context

Mneme's guarantees rest on two boundaries: the verified decision kernel takes
every policy decision, and storage changes only through validated commands
with an actor, scope and evidence. Agents already extend Mneme from outside
through the agent API and MCP, and their changes arrive as proposals.

## Goals

- Let third-party code add commands, views and importers inside the window.
- Keep the kernel and storage boundaries, scopes and forgetting intact.

## Non-goals

- Native plugins, scripting with the host's privileges, or network access.
- Restyling, which theme files cover.

## Decisions

### 1. WebAssembly components

Plugins are WebAssembly components run by an embedded runtime with fuel and
memory limits and a wall-clock deadline per call. Native code was rejected: it
cannot be sandboxed inside the process. A JavaScript runtime was rejected by the
project's no-JavaScript-runtime rule.

### 2. Capabilities, not access

The host interface exposes only what a manifest requests and the reader grants
for a vault: `notes.read` (committed sources of granted scopes, through the
note index and the same eligibility checks), `proposals.write`,
`palette.command`, `view.layout` and `import.files` (bytes the reader
picked, never paths). There is no ambient file, network or clock access.

### 3. Changes are proposals

A plugin returns proposals; they carry the plugin's identity as provenance and
wait in the Inbox. Importers return converted notes and a report the reader
confirms. Nothing a plugin does commits by itself.

### 4. Identity and grants

A plugin is identified by its manifest name and content digest; changing the
code changes the digest and asks for the grants again. Grants are kept per
vault in the vault's settings and can be revoked; a revoked or changed plugin
does not run.

### 5. Failure

A plugin that exceeds its limits, traps or returns malformed data is stopped
for that call and reported; it never blocks the window, because calls run off
the UI thread like other background work.
