# Add inline Datalog query blocks in AsciiDoc notes

## Why

Datalog views over Mneme's committed knowledge graph are currently only accessible from CLI commands (`mneme memory query`) and programmatic APIs. Surfacing bounded, read-only `[mneme-query]` blocks directly inside AsciiDoc notes turns Datalog into a live note-authoring workflow (maps of content, shared-artifact tables, and proposed-relation review views) in both `mneme document preview` and `mneme-desktop` (issue [#94](https://github.com/OnixResearch/mneme/issues/94)).

## What Changes

- Recognize `[mneme-query, ...]` block attributes in AsciiDoc notes, supporting both standing rule bundles (e.g. `proposed_links`, `shared_artifact`, `co_author`, `unlinked_entities`, and base predicates) and inline read-only Datalog rule bodies inside `---- ... ----` listing blocks.
- Evaluate `[mneme-query]` blocks strictly read-only (`publish: false`) against the pinned workspace revision (`--at` / `--revision` in `mneme document preview`, current committed revision in `mneme-desktop`) with explicit row, work, and wall-clock time limits.
- Render deterministic tables and lists with clickable links (`mneme://record/<hex>` in HTML preview, `Message::OpenNote` in `mneme-desktop`) to matched documents and entities.
- Surface structured non-fatal diagnostics in both HTML and desktop UI when a query exceeds its row/work/time budget or fails validation, without failing the rest of the document preview.

## Capabilities

### New Capabilities

- `inline-datalog-queries`: bounded, read-only, revision-pinned `[mneme-query]` Datalog blocks in AsciiDoc note previews.

### Modified Capabilities

None.

## Dependencies

- `add-datalog-views`: bounded Datalog engine and `Service::build` / `query_build`.
- `add-asciidoc-documents`: AsciiDoc parsing and `mneme document preview`.

## Impact

- Engine (`mneme-core/crates/mneme-doc`): new `datalog` module and `PreviewHost` integration in `preview.rs` / `lib.rs`.
- Desktop (`mneme-desktop`): `Block::Query`, `ShellBlock::Query`, `preview::queries::of_datalog_blocks`, and `datalog_query_block` rendering.
- CLI tests (`mneme-cli/tests/inline_datalog.rs`): end-to-end `mneme document preview` tests for standing queries, historical revision pinning, read-only guarantee, and over-budget diagnostics.
