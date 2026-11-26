# Tasks

## Phase 1 — `ingest --retain-pdf` ↔ `pages convert` Pipeline
- [ ] Populate `MediaExtent::Pages` in `ingestcmd.rs:299, 701-705` (and verify compatibility with `pages/read.rs:15-28`).
- [ ] Wire `--convert adoc|epub|both` in `ingestcmd.rs:78-85` to `pagescmd::convert::convert_source` and update `:pdf-source:` when re-ingesting with `--retain-pdf` (`ingestcmd.rs:196, 339`).

## Phase 2 — `code` Indexing & Proposal Review Fixes
- [ ] Remove the `if selectors.is_empty()` guard in `codecmd.rs:796-808` so all tombstoned records are emitted in `RetentionCommit::selectors`.
- [ ] Refactor `run_import_clones` (`codecmd.rs:838, 886-901`) to accept already-read text so piped stdin (`-`) works for `vein` JSON auto-detection.
- [ ] Update `mneme-desktop/src/model/cluster.rs:2010-2080` (`decide_edge_in`) to revise companion `Proposal` records alongside decided `ast_clone_of` relations.
- [ ] Tombstone removed backticked doc-symbol refs in `codecmd.rs:648-650, 972-1090`, allow scanning cross-scope notes, and replace full `workspace.snapshot()` scans in `codecmd.rs`, `ingestcmd.rs`, and `relationscmd.rs` with `#89` SQLite projection queries.

## Phase 3 — Read-Only Handles, `verify_span_range`, & Tests
- [ ] Switch `cluster.rs:309-318`, `preview/queries.rs:70`, `agentcmd/datalog_repl.rs:427`, `synccmd.rs:782, 789, 829` (no `identity.key` creation in `sync status`), and read-only CLI commands to `open_read_only[_with_cache]`.
- [ ] Wire `minercmd.rs:418-445` and `cluster.rs:1948` to framing-aware `workspace.verify_span_range`.
- [ ] Add end-to-end integration tests for every seam above and verify `just check`, `cargo-octet`, and `mneme-cli` / `mneme-desktop` test suites pass.
