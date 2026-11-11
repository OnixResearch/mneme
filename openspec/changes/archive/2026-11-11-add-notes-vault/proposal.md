# Add the notes vault shell

## Why

The first workspace interface exposed Mneme's canonical panels as one long
developer-oriented scroll: it opened a single document named on the command
line, showed the source twice as plain text, and had no way to list, create, or
navigate between notes. People who write in Obsidian, Notion, or Logseq expect a
vault of notes, a persistent navigation column, a rendered reading view next to
the source, and links that reveal their backlinks. Without that shell the
implemented memory capabilities are hard to reach and the product does not feel
like a writing tool.

## What Changes

- Add a scoped vault inventory of committed documents with stable identities,
  titles, paths, and pending-draft markers, listed in deterministic order.
- Add note creation that writes an exact AsciiDoc working file and commits it
  through the existing document coordinator; no UI path writes SQLite or blobs.
- Add `[[wiki-link]]` parsing with alias and heading forms, resolution against
  note titles and paths, explicit unresolved/ambiguous results, and backlinks
  computed from committed in-scope sources with a declared scan bound.
- Replace the plain-text duplicate preview with a rendered AsciiDoc subset:
  headings, paragraphs, bullet and ordered lists, listing blocks, quote blocks,
  admonitions, rules, inline emphasis, monospace, and links that open notes.
- Replace the single scrolling page with a persistent three-pane shell: a notes
  sidebar, a source editor with a live rendered preview, and a context panel for
  links, properties, and the existing memory panels.
- Keep the existing revision, scope, erasure-generation, evidence, and recall
  behavior reachable, but behind context tabs instead of stacked on the page.
- Add keyboard navigation for the vault: quick filter, new note, open, save, and
  preview toggle.

## Capabilities

### New Capabilities

- `notes-vault`: A local, source-first notes shell that lists, creates, opens,
  renders, and links committed AsciiDoc documents inside one authorized scope
  while preserving canonical identity and provenance.

### Modified Capabilities

None. The workspace interface keeps its behavior; this change adds a navigation
and rendering shell over it.

## Impact

The desktop crate gains vault, note-link, and preview modules plus a rebuilt
view. `mneme-doc` gains a bounded document listing query. Backlinks and wiki
links are derived presentation state and are not canonical records, so no schema
migration is required. The preview remains a documented safe subset rather than
a lossless AsciiDoc round trip.

## Dependencies

- [add-workspace-ui](../2026-11-11-add-workspace-ui/proposal.md) supplies
  the desktop controller, drafts, revalidation, and memory panels.
- [add-asciidoc-documents](../2026-11-10-add-asciidoc-documents/proposal.md)
  supplies exact source revisions, document identity, imports, and anchors.
- [add-hybrid-recall](../2026-11-10-add-hybrid-recall/proposal.md) keeps
  bounded search available in the context panel.
