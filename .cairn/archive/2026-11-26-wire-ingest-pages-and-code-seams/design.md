# Design: Wire `ingest` ↔ `pages`, `code` Indexing Fixes, `open_read_only`, & `verify_span_range`

## 1. End-to-End `ingest --retain-pdf --convert` Pipeline
- When `ingestcmd.rs` retains a PDF (`--retain-pdf`), inspect page count via the shared PDF page-count helper and record `MediaExtent::Pages { page_count }` on the `SourceRevision` (and harden `pages/read.rs:15-28` so valid `application/pdf` originals work seamlessly).
- Wire `--convert adoc|epub|both` directly to `pagescmd::convert::convert_source`, passing `meta.source_url` so `arxiv-html` and PDF conversion emit `derived` provenance (`#91`).
- On re-ingest with `--retain-pdf` when the paper's `.adoc` already exists without `:pdf-source:`, update the `.adoc` attribute deterministically in the same revision.

## 2. `mneme code` Correctness & Metadata Projection Adoption
- Remove the `if selectors.is_empty()` guard in `codecmd.rs:796-808` so every tombstoned record is included in `RetentionCommit::selectors`.
- Refactor `run_import_clones` to accept an already-read `&str` payload (`import_clones_from_str`) so `run_ingest_oracle` passes the buffered stdin payload once when auto-detecting `OracleFormat::Vein`.
- In `mneme-desktop/src/model/cluster.rs:2010-2080` (`decide_edge_in`), look up any companion `Proposal` record linked to the decided `Relation` and commit its matching status transition atomically in the same revision.
- Extend `link_document_symbol_refs` to diff removed backticked symbol refs (tombstoning deleted `mentions_symbol` edges) and accept optional `--doc-scopes` (including `user:*` notes).
- Replace full `workspace.snapshot()` scans in `codecmd.rs`, `ingestcmd.rs`, and `relationscmd.rs` with bounded `#89` SQLite projection queries (`query_entities`, `query_documents`).

## 3. Strict Read-Only Handles & Framing-Aware `verify_span_range`
- Replace `Workspace::open` / `open_with_cache` with `Workspace::open_read_only` / `open_read_only_with_cache` across `cluster.rs:309-318`, `preview/queries.rs:70`, `agentcmd/datalog_repl.rs:427`, `synccmd.rs:782, 789, 829`, and read-only CLI commands (`entitycmd`, `workspacecmd`, `documentcmd`, `gwcmd`, `datalogcmd`). Make `sync status` report `"identity": null` when `identity.key` does not exist instead of creating it on disk.
- Wire `minercmd.rs:418-445` (`verify_span_against_digest`) and `mneme-desktop/src/model/cluster.rs:1948` (`read_retained_span_excerpt`) to framing-aware `workspace.verify_span_range(digest, range)`.

## Verification Plan
- CLI E2E test: `mneme ingest --retain-pdf --convert both` on an offline fixture PDF succeeds end-to-end and passes `mneme pages original` + `mneme workspace verify`.
- CLI test: `mneme code index` incremental deletion asserts `selectors.len() == suppressions.len()`; piping `vein` JSON via `--input -` to `mneme code ingest-oracle` succeeds.
- Desktop test: accepting/rejecting an `ast_clone_of` edge updates both the `Relation` and its companion `Proposal`.
- Read-only test: running `sync status`, `entity find`, `document list`, and MCP REPL on a read-only (`chmod 0555`) vault succeeds with zero file writes.
