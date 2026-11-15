# Add graph import

## Why

People moving from Logseq and Notion need their pages, daily notes, database rows and internal links in Mneme without silently dropping source constructs ([#42](https://github.com/OnixResearch/mneme/issues/42)).

## What Changes

- Convert Logseq pages and dated journals to Markdown notes, map page namespaces to folders, and turn page and block properties into note properties.
- Convert Notion Markdown pages, remove trailing page IDs and rewrite resolved local links.
- Convert CSV databases into property-bearing row notes plus a `mneme-view` table note.
- Commit an import report note and open it after each import. The report lists converted notes, retained constructs, omitted files and commit failures.
- Add bounded filesystem discovery and an RFC 4180 CSV reader with explicit supported limits.

## Capabilities

### New Capabilities

- `graph-import`: importing Logseq graphs and Notion exports into the notes vault.

### Modified Capabilities

None.

## Impact

The pure conversion core in `mneme-notes::vault::imports`, the desktop vault import path and palette, and the `ui/import` acceptance suite. The engine and dependencies are unchanged. Imports walk at most 10,000 files at depth 16 and 64 MiB of UTF-8 source; one file is at most 8 MiB. CSV supports quoted fields, doubled quotes, commas and embedded line breaks, with 5,000 rows, 256 columns and 64 KiB per field. Invalid or unsupported entries are listed in the report.

## Dependencies

- [add-notes-vault](../archive/2026-11-11-add-notes-vault/proposal.md) supplies the committed note vault and note index.
- [add-markdown-notes](../archive/2026-11-14-add-markdown-notes/proposal.md) supplies Markdown notes and links.
- [add-structured-views](../archive/2026-11-14-add-structured-views/proposal.md) supplies the `mneme-view` table syntax.
