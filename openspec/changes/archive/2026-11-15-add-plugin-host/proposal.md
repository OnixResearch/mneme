# Add a sandboxed plugin host

## Why

Mneme can be driven from its CLI, agent API and MCP server, but cannot be
extended inside the window ([#40](https://github.com/OnixResearch/mneme/issues/40)).
This change adds a sandboxed plugin host: third-party WebAssembly modules add
commands, views and importers, each gated by capabilities the reader grants per
vault, with no file, network or clock access and no direct storage writes.

## What Changes

- Plugins are folders `<configuration directory>/plugins/<name>/` holding a
  `manifest.json` and a `plugin.wasm` core WebAssembly module; the folder name
  must equal the manifest's name. The manifest declares `format: "mneme.plugin"`,
  name, title, version, `abi: 1`, capabilities, commands, and optional importer
  and layout extension points.
- The wasmi 2.0.0 interpreter runs the module; the component model was not
  used, because it needs wasmtime, whose compiler and size were rejected (it
  also generates machine code at run time, which Android restricts). Native
  plugins and a JavaScript runtime stay rejected.
- Capabilities: `notes.read`, `proposals.write`, `palette.command`,
  `view.layout`, `import.files`. A manifest is refused when it declares an
  extension point without its capability or a capability without its extension
  point, asks for an unknown capability, or names another abi.
- The host interface exposes only `input`, `output` and `read_note` from module
  `mneme`; a module importing anything else is not loaded. `read_note` copies a
  committed source, written as a JSON string, only with `notes.read` and only
  when the name resolves to exactly one note of the vault's index; otherwise it
  returns -1 and copies nothing.
- A call's request is JSON (`command`, `layout`, `import`); its answer is JSON
  with `message`, `edits`, `markdown`, `notes`, with unknown fields refused.
  Edits arrive only from a command with `proposals.write`, Markdown only from a
  layout (which must return it), and created notes only from an import.
- Limits per call: 100,000,000 units of fuel (about a tenth of a second in a
  release build), 32 MiB of linear memory, one memory, instance and table,
  10,000 table elements, a trap when growth is refused; each call runs on its
  own thread (8 MiB stack) started from a background task, never on the UI
  thread; answers are at most 4 MiB. A plugin that runs out of fuel, exceeds
  its memory, traps or answers malformed data is stopped and the reason shown.
- Grants are per vault, kept in the vault's settings file in Mneme's
  configuration directory (never inside the vault), section `plugins`, as the
  digest of the manifest and module bytes plus the granted capabilities. The
  reader ticks capabilities in the Plugins panel (palette entry "Plugins…") and
  presses Grant; Revoke removes the grant. Changed code (another digest) does
  not run until granted again; an answer that arrives after its plugin changed
  or was revoked is dropped.
- Edits wait in the Inbox: at most 32, kept in the vault's settings (section
  `plugin-edits`), shown with the plugin, the note, its path, added and removed
  line counts and the first changed lines. Accept commits the whole proposed
  text through the note's normal save as the reader's own commit; it is refused
  while the note has a draft or when its committed source changed after the
  plugin proposed (the edit keeps the digest of the source it was proposed
  against). Reject drops it. An accepted edit leaves the Inbox once the re-read
  index holds its text.
- Layouts: a `mneme-view` block with `layout: plugin` and `plugin: <name>` runs
  like a table; its rows go to the plugin, whose Markdown is rendered read-only
  with the window's own renderer, and it is laid out again when the rows change.
- Imports: the palette entry "<plugin title>: <importer title>…" opens a form
  for file paths; at most 64 files, 8 MiB each and 32 MiB together, UTF-8 text
  only; the plugin receives names and text, never paths; its notes are listed for
  review and created only after "Create these notes".
- Plugins run on the desktop only; the Android companion does not load them.
- A command's request names the open note only when the plugin has
  `notes.read`.

## Capabilities

### New Capabilities

- `plugin-host`: sandboxed plugins with explicit capabilities.

### Modified Capabilities

None.

## Impact

App only: `mneme_notes::vault::plugins`, `mneme_desktop::notes::workers::plugins`,
`mneme_desktop::shell::desktop::plugins`, the `ui/plugins` acceptance suite,
grant and waiting-edit storage in the vault's settings (manifests and modules
stay in the plugins folder), the Plugins panel, palette, view and import
extension points, and the Inbox's plugin edits. The decision kernel and
storage boundaries are unchanged: plugins only read and propose.

## Dependencies

- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md)
  supplies the Inbox.
- [add-note-navigation](../2026-11-14-add-note-navigation/proposal.md)
  supplies the command palette.
- [add-structured-views](../2026-11-14-add-structured-views/proposal.md)
  supplies view blocks.
