# Add bookmarks

## Why

The notes sidebar and command palette can find notes, headings and searches,
but do not keep a chosen target at hand. Issue [#29](https://github.com/OnixResearch/mneme/issues/29)
requests durable favorites like Obsidian, Logseq and Notion.

## What Changes

- Add a sidebar Bookmarks section with ordered, clickable note, heading and search targets.
- Add palette commands for the open note, the heading holding the caret, and the current sidebar search; expose removal and use buttons for reordering.
- Persist each vault's bookmarks in the `bookmarks` section of its existing prefs store; keep them in memory for the session when no store is available.
- Store note targets by document id, derive current titles from the vault index, and keep forgotten or archived notes visible as missing until removed.

## Capabilities

### New Capabilities

- `bookmarks`: bookmark navigation targets in the desktop sidebar and keep them per vault.

### Modified Capabilities

None.

## Impact

The desktop shell gains bookmark commands and sidebar controls. `mneme-desktop::notes::pins`
holds target encoding, index resolution and ordering logic. The existing prefs
store owns writes; the workspace engine and workspace directory are unchanged.
The `ui/bookmarks` acceptance suite exercises a real store and vault index.

## Dependencies

- [add-note-navigation](../archive/2026-11-14-add-note-navigation/proposal.md) supplies the palette, outline jump and stable note navigation.
- [add-note-management](../archive/2026-11-11-add-note-management/proposal.md) supplies note rename, archive and forgetting behavior.
