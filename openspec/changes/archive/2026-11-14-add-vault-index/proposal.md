# Add a per-revision vault index

## Why

The notes shell stopped being usable past a few hundred notes. Every backlink
list and every content search read each note through its own full document
context, so one open of a note in a 1,000-note vault took about 29 seconds, a
search scanned only 500 notes and reported itself incomplete, and the sidebar
showed only the first 500 notes. Obsidian, Notion and Logseq treat a vault of
thousands of notes as normal; Mneme cannot compete as a notes application until
navigation, links and search stay interactive at that size.

## What Changes

- Add `mneme-notes`, a pure functional core for the notes experience: wiki-link
  parsing and resolution, a per-revision note index, exhaustive backlinks,
  search over every indexed note, the vault list filter and a list window for
  virtualized rendering. It has no storage, clock or environment access and is
  declared as an Octet core scope; storage is reached through its
  `CatalogSource` port.
- Read the vault catalog with one engine session per revision. The engine pins
  one snapshot for many reads, filters a scope before reading any source, loads
  retained history only for sources pinned at a non-current revision, carries
  the committed digest from preparation to commit instead of reloading the base
  revision, and commits a batch of working files as one revision.
- Derive the sidebar listing, outgoing links, backlinks, link resolution and
  search from the index without another storage read. Remove the 500-note
  display, backlink-scan and search-scan caps; keep explicit bounds and
  labels: an index bound of 100,000 notes, a 512 KiB per-note source bound and a
  20-hit result limit.
- Render only the visible rows of the note list, so the sidebar lists every
  note in the scope.
- Open a note from one engine session, take its property selection from the
  loaded state, and read the engine table, graph and checkpoint panels only while
  the Engine tab is shown.

## Capabilities

### New Capabilities

- `vault-index`: A pure, per-revision note index that serves the vault listing,
  links, backlinks, link resolution and search of one authorized scope from one
  catalog read, with virtualized listing.

### Modified Capabilities

- `notes-vault`: the inventory is no longer capped at 500 notes for display;
  backlinks are exhaustive over the indexed scope.
- `note-management`: search examines every indexed note instead of the first
  500.

## Impact

New application crate `crates/mneme-notes` (pure core, Octet core scope) and
desktop shell changes in `notes.rs`, `main.rs`, `reads.rs` and `views.rs`. The
engine pin advances to the `mneme-core` revision that adds `DocumentReads`,
`list_sources_in`, targeted history for pinned sources and
`import_working_files`. No ledger schema, digest or commit semantics change.
The evaluation harness gains the `ui/vault-index` suite.

## Dependencies

- [add-notes-vault](../2026-11-11-add-notes-vault/proposal.md) supplies
  the vault inventory, wiki links, backlinks and sidebar.
- [add-note-management](../2026-11-11-add-note-management/proposal.md)
  supplies archive paths and committed-source search.
- [add-asciidoc-documents](../2026-11-10-add-asciidoc-documents/proposal.md)
  supplies document identity, pinned sources and includes.
- [extract-headless-engine](../2026-11-13-extract-headless-engine/proposal.md)
  supplies the pinned engine revision this change advances.
