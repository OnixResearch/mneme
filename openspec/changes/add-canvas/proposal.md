# Add canvas

## Why

Obsidian Canvas and Logseq whiteboards arrange notes on a spatial surface.
Mneme has no free-form canvas ([#35](https://github.com/OnixResearch/mneme/issues/35)).

## What Changes

- Read and write JSON Canvas 1.0 `.canvas` files, retaining unknown fields and
  node kinds Mneme does not draw.
- Add a canvas pane with note, text and group cards, edges, pan, zoom, movement,
  resizing, text editing, atomic saves and one-step undo.
- Rewrite file-card paths when Mneme renames, archives or restores a note.

## Capabilities

### New Capabilities

- `canvas`: JSON Canvas files and an editable spatial note surface.

### Modified Capabilities

None.

## Impact

App-only: the desktop `notes::canvas` interchange and file layer, `Vault` note
moves, the shell palette and canvas pane, and the `ui/canvas` acceptance suite.
The engine and note format are unchanged.

## Dependencies

- [add-folder-vaults](../archive/2026-11-14-add-folder-vaults/proposal.md)
  supplies folder vaults that can carry Obsidian-readable files.
- [add-note-navigation](../archive/2026-11-14-add-note-navigation/proposal.md)
  supplies indexed paths and note opening after a card click.
