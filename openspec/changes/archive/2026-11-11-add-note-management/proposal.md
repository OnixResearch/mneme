# Add note management and content search

## Why

The notes vault can list, create, open, render, and link committed notes, but a
note's title and path are fixed at creation. There is no way to rename a note
after a typo, no way to set one aside without deleting it, and the quick filter
only matches titles and paths. Obsidian, Notion, and Logseq all treat rename,
archive, and content search as core navigation. This change adds the reversible
parts of note management and a bounded content search over committed sources.

## What Changes

- Extend the document move command with an optional title so one commit can
  rename the title, the logical path, or both without changing document
  identity, source bytes, or provenance.
- Add vault archive and restore operations as recoverable path moves under an
  `archive/` prefix. Archived notes are hidden by default and explicitly
  labelled; nothing is deleted.
- Add bounded content search over committed note sources: case-insensitive
  title, path, and source substring matches with a short snippet, explicit
  bounds, and a non-exhaustive label. Content search runs only on an explicit
  submit, not on every keystroke.
- Add rename, archive/restore, and search controls to the shell. Rename and
  archive refuse while an unsaved draft exists so a stale draft cannot move the
  note back or overwrite the new title.

## Capabilities

### New Capabilities

- `note-management`: Reversible note rename, archive/restore, and bounded
  committed-source search inside one authorized scope.

### Modified Capabilities

None. The notes vault keeps its listing, creation, link, and preview behavior.

## Impact

`mneme-doc` gains an optional title on the existing move request and a rename
path through the same commit coordinator. The desktop vault gains archive,
restore, and search queries; the shell gains a note-settings section, an
archived toggle, and submitted search results. No schema migration, second
index, or deletion path is introduced. Explicit forget remains a retention
operation and is not wired to a "delete" control in this change.

## Dependencies

- [add-notes-vault](../2026-11-11-add-notes-vault/proposal.md) supplies
  the vault inventory, note creation, sidebar, and context panel.
- [add-asciidoc-documents](../2026-11-10-add-asciidoc-documents/proposal.md)
  supplies document identity, move semantics, and exact source revisions.
- [add-retention-and-retraction](../2026-11-10-add-retention-and-retraction/proposal.md)
  remains the only erasure path; this change does not add a delete control.
