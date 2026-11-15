# Design: add-canvas

## Context

JSON Canvas 1.0 stores positioned nodes and edges as JSON. Mneme already has a
folder vault and a per-revision note index, but it does not store spatial
documents. The desktop shell owns presentation and the Vault owns note moves.

## Goals

- Open and save the shared JSON Canvas 1.0 subset without dropping unknown
  fields or node kinds.
- Arrange file, text and group nodes on a native Iced surface and open note cards.
- Keep folder canvases with their notes and keep workspace canvases outside the
  workspace directory.
- Keep file writes bounded and atomic, and make the last saved change undoable.

## Non-goals

- Drawing or editing URL-link nodes, images, plugins, or unsupported future node
  kinds. Their data remains in the file.
- Multiple simultaneous windows editing one canvas, redo, or a general-purpose
  canvas format beyond JSON Canvas 1.0.

## Decisions

### 1. Data model and interchange

`notes::canvas::Document` parses and serializes the JSON Canvas top level,
generic node fields, text/file/link/group fields, edge endpoints, optional
sides, ends, colors and labels. Flattened JSON maps retain other fields on the
document, nodes and edges. Unknown node type strings remain intact but are not
drawn. File and text nodes plus groups are drawn; link nodes and other kinds
remain unchanged on save. Reads and writes are limited to 2 MiB and 10,000
nodes or edges. The geometry core selects the topmost drawn node and computes
explicit or nearest-side edge anchors.

### 2. File location and writes

Folder-vault canvases live under the folder root, so sync tools carry them and
Obsidian opens them. Workspace-vault canvases live under
`$XDG_CONFIG_HOME/mneme/canvases/<workspace-path-digest>` (or the equivalent
Mneme configuration directory), not in the workspace. Without a configuration
directory a workspace canvas action refuses to write. A user enters a relative
`.canvas` path; parent components and symlink paths are refused. A serialized
file is staged beside its destination, synced, and renamed atomically. One
folder operation visits at most 1,000 canvas files, 10,000 directories,
100,000 filesystem entries and 32 directory levels.

### 3. Editing and drawing

The pane draws note file cards with the indexed note title and first non-empty
source line, text cards and group containers. Existing edge labels and sides
are drawn; the default arrow at the target is shown. Dragging an empty area
pans, the wheel zooms around the pointer, card bodies move cards, bottom-right
handles resize them, and card edges create edges. A text card is edited in a
multiline editor. Each committed spatial or text edit atomically saves the
document; one in-memory history entry restores the previous saved document.

### 4. Note moves

Before a rename, archive or restore commits, the Vault parses every `.canvas`
file under its configured directory and prepares exact `file` path rewrites.
After the note move commits, those files are atomically replaced, with earlier
canvas writes rolled back if a later write fails. Invalid canvases or a stale
external edit refuse the update rather than being silently overwritten. This
keeps the Vault move path responsible for file-card identity in both folder and
workspace vaults.
