# Add structured views

## Why

Notion and Obsidian let a note carry fields — a status, a due date, an owner —
and show notes as tables and boards built from those fields, and Obsidian draws
the vault's links as a graph. Mneme read only the title and binding from front
matter; the rest was text, there was no way to see notes side by side by their
fields, and the links were visible one note at a time.

## What Changes

- Note properties: the fields of Markdown front matter (`name: value`,
  `name: [a, b]` or `- item` lists) and the attribute entries of an AsciiDoc
  header are read with a kind (text, number, date, checkbox, list). The
  Properties tab lists them, edits a value in place, adds and removes one, and
  toggles a checkbox; each change is one undoable edit of the source.
- Table and board views: a Markdown `mneme-view` fenced block defines a view
  by `layout`, `from` (all, `#tag` or a folder), `where` filters, `columns`,
  `sort`, `limit`, and for a board `group` and `lanes`. The preview shows it
  from the committed index: a table of titles and property columns, or a board
  of lanes whose cards move to the neighbouring lane by committing the note's
  property. The palette inserts a table or board template. A view that cannot
  be read says why.
- The link graph: a Graph pane draws the open note's notes within two links, or
  the vault's most linked notes, laid out by a deterministic force simulation;
  dragging pans, the wheel zooms and a click opens a note.

## Capabilities

### New Capabilities

- `structured-views`: note properties, table and board views, and the link
  graph.

### Modified Capabilities

None.

## Impact

App only: `mneme_notes::vault::properties`, the index's per-note properties,
tags and link pairs, `mneme_notes::listing::{query, graph}`, the preview's
`Block::View` and `preview::queries`, `Vault::set_property`, the desktop graph
canvas (the iced `canvas` feature, adding the `lyon` crates to the lock file),
the Properties tab, view rendering, the Graph pane, and the `ui/structured`
acceptance suite. The engine is unchanged.

## Dependencies

- [add-note-navigation](../2026-11-14-add-note-navigation/proposal.md)
  supplies tags, folders and the palette the views use.
- [add-markdown-notes](../2026-11-14-add-markdown-notes/proposal.md)
  supplies front matter and fenced blocks.
- [add-vault-index](../2026-11-14-add-vault-index/proposal.md)
  supplies the committed index views and the graph read.
