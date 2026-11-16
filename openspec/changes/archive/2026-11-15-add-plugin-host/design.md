# Design: add-plugin-host

## Context

Mneme's guarantees rest on two boundaries: the verified decision kernel takes
every policy decision, and storage changes only through validated commands with
an actor, scope and evidence. Agents already extend Mneme from outside through
the agent API and MCP, and their changes arrive as proposals. Plugins extend
it inside the window the same way.

## Goals

- Let third-party code add commands, views and importers inside the window.
- Keep the kernel and storage boundaries, scopes and forgetting intact.

## Non-goals

- Native plugins, a JavaScript runtime, or network access.
- Restyling, which theme files cover.
- The component model: it needs wasmtime, whose compiler and size were
  rejected, and it generates machine code at run time, which Android restricts.
- Plugins on Android: the companion does not load them.

## Decisions

### 1. Core WebAssembly under wasmi

Plugins are core WebAssembly modules run by the wasmi 2.0.0 interpreter, with
fuel and memory limits and a trap when growth is refused. Native code was
rejected: it cannot be sandboxed inside the process. A JavaScript runtime was
rejected by the project's no-JavaScript-runtime rule. The component model was
rejected because it needs wasmtime.

### 2. Capabilities, not access

The host interface exposes only what a manifest requests and the reader grants
for a vault: `notes.read` (committed sources of the vault scope's notes,
through the note index the rest of the window reads), `proposals.write`,
`palette.command`, `view.layout` (the titles, paths and cells of the rows of
the views that name the plugin, which the reader selected by writing the view)
and `import.files` (the names and UTF-8 text of files the reader picked, never
their paths). There is no ambient file, network or clock access. A module
imports only `input`, `output` and `read_note` from module `mneme`; one that
imports anything else is not loaded.

### 3. Changes are proposals

A plugin returns proposals; they carry the plugin's identity as provenance and
wait in the Inbox. Importers return converted notes and a report the reader
confirms. Nothing a plugin does commits by itself; accepting an edit commits
the whole proposed text through the note's normal save as the reader's own
commit.

### 4. Identity and grants

A plugin is identified by its manifest name and content digest; changing the
code changes the digest and asks for the grants again. Grants are kept per
vault in the vault's settings and can be revoked; a revoked or changed plugin
does not run, and an answer that arrives after its plugin changed or was
revoked is dropped.

### 5. Failure

A plugin that exceeds its limits, traps or returns malformed data is stopped
for that call and reported; it never blocks the window, because calls run off
the UI thread on their own thread with an 8 MiB stack.

### 6. Sandboxing limits

Each call gets 100,000,000 units of fuel, 32 MiB of linear memory, one
memory, instance and table, 10,000 table elements, a trap when growth is
refused, and at most 4 MiB of answer. `read_note` copies a committed source
written as a JSON string only with `notes.read` and only when the name resolves
to exactly one note; it returns -1 and copies nothing otherwise.

Fuel stands in for a wall-clock deadline: no host function blocks or waits,
so the fuel bounds how long a call runs. wasmi 2.0 has no epoch interruption;
fuel is the bound it checks while a call runs.

### 7. The host interface

A plugin folder holds `manifest.json` and `plugin.wasm`:

```json
{
  "format": "mneme.plugin",
  "name": "word-count",
  "title": "Word count",
  "version": "1.0",
  "abi": 1,
  "capabilities": ["notes.read", "proposals.write", "palette.command"],
  "commands": [{ "id": "count", "title": "Count words" }]
}
```

`importer` and `layout` are titles that come with `import.files` and
`view.layout`. The module imports these functions from module `mneme`, all
on `i32` values:

- `input(ptr, cap) -> len` copies up to `cap` bytes of the request to `ptr`
  and returns the request's whole length;
- `output(ptr, len) -> 0` hands back the answer, once per call;
- `read_note(name_ptr, name_len, out_ptr, out_cap) -> len` copies up to
  `out_cap` bytes of a note's committed source, written as a JSON string, and
  returns its whole length, or -1. A source over 4 MiB reads as -1.

It exports `memory` and `mneme_run: () -> i32`, which returns 0 after
`output`. Requests and answers are JSON:

- a command: `{"call": "command", "command": "<id>", "note": "<title>" | null}`,
  naming the open note only with `notes.read`;
- a layout: `{"call": "layout", "columns": [...], "rows": [{"title", "path",
  "cells": [...]}], "total": n}`, the rows of the view that names the plugin;
- an import: `{"call": "import", "files": [{"name", "text"}]}`;
- an answer: `{"message"?, "edits"?: [{"note", "text"}], "markdown"?, "notes"?:
  [{"path", "title", "text"}]}`, where an edit's `text` is the note's whole new
  text and unknown fields are refused.
