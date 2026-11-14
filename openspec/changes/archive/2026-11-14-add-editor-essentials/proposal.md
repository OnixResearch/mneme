# Add editor essentials

## Why

A notes application is judged by its editor. The desktop editor had none of
what Obsidian, Notion and Logseq users expect: no undo, no find, monochrome
source, `[[` links typed from memory, every save by hand, and a preview that
showed tables and checklists as plain text.

## What Changes

- Undo and redo (Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y) over the note's source, one
  step per word, delete run, line break, paste or shell change, bounded in
  steps and bytes, with every step persisted as the draft.
- A find and replace bar (Ctrl+F): matches counted and selected in order, with
  or without case, replace one or all; replace all is one undo step.
- AsciiDoc highlighting in the source editor: titles, headings, attributes,
  block titles, list markers, checklist boxes, delimiters, verbatim and comment
  blocks, admonitions, links, macros, strong, emphasis and monospace.
- `[[` link completion from the vault index: candidates by title prefix, then
  title and path matches; Tab or Enter inserts `Title]]`.
- Autosave: a draft is committed after two seconds without typing, and held
  with a stated reason while a command runs, the note is unavailable, the draft
  is based on an older revision, or an automatic save of the same text failed.
- The preview renders `|===` tables with optional header rows, renders
  checklist items with boxes that toggle the item's source line, and hides
  `//` line comments.

The pure logic lives in `mneme_notes::editing`; the desktop shell applies it to
the widget and persists changes through the existing draft path.

## Capabilities

### New Capabilities

- `note-editing`: undo and redo, find and replace, source highlighting, link
  completion, autosave policy and checklist toggles for one note's source.

### Modified Capabilities

- `notes-vault`: the preview subset adds tables and checklists and hides line
  comments.

## Impact

New core module `mneme_notes::editing` and desktop shell module `editing`;
preview parser and views extended; new `ui/editor` acceptance suite. No ledger,
engine or command-contract change: every edit still becomes a draft and every
commit still goes through the existing save command.

## Dependencies

- [add-vault-index](../2026-11-14-add-vault-index/proposal.md) supplies
  the index link completion reads.
- [add-asciidoc-documents](../2026-11-10-add-asciidoc-documents/proposal.md)
  supplies the source format and the save path.
- [fix-draft-custody](../2026-11-14-fix-draft-custody/proposal.md)
  supplies the draft persistence every edit goes through.
