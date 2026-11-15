# Add rendered editing

## Why

Obsidian's Live Preview, Logseq and Notion show formatted text where it is
written. Mneme split the note pane between a raw source editor and a read-only
preview, so a note was read in one place and written in another and each got
half the width ([#22](https://github.com/OnixResearch/mneme/issues/22)).

## What Changes

- A rendered view, the default, shows the whole note rendered at full width.
  Clicking a part — a paragraph, heading, list, quote, table, code block or
  view — opens that part's source in place; the rest stays rendered.
- Editing an open part edits the note: undo and redo, autosave, drafts, find
  and replace, link completion and checklist toggles work unchanged.
- Arrow keys move to the neighbouring part at a part's edge, Escape renders
  every part again, and a click below the last part writes a new one.
- **Edit source** (Ctrl+E) shows the whole source in one editor and back; the
  side-by-side preview is gone.

## Capabilities

### New Capabilities

- `rendered-editing`: editing a note in place, one rendered part at a time.

### Modified Capabilities

None.

## Impact

App only: `mneme_notes::editing::outline::parts`, `preview::parse_parts`, the
editor shell's part editor, the note pane, the palette and Ctrl+E, and the
`ui/rendered` acceptance suite. The engine is unchanged.

## Dependencies

- [add-editor-essentials](../2026-11-14-add-editor-essentials/proposal.md)
  supplies undo, find, completion and autosave.
- [add-markdown-notes](../2026-11-14-add-markdown-notes/proposal.md)
  supplies the Markdown reading view the parts render with.
