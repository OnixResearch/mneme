# Why

Post-merge app-layer audit of `mneme@73a3e41` revealed broken end-to-end seams where independently developed PRs (`#88`, `#89`, `#93`, `#99`, `#103`, `#108`, `#125`, `#136`) do not yet compose cleanly:

1. **Broken `mneme ingest --retain-pdf` ↔ `mneme pages convert|original|render` pipeline:**
   - `crates/mneme-cli/src/ingestcmd.rs:299, 701-705` stores PDFs with `media_extent: None` while writing `:pdf-source: mneme-pages:<id>/<rev>` into the paper's `.adoc` file. `crates/mneme-desktop/src/model/media/pages/read.rs:15-28` (`page_original`, used by `pagescmd/convert.rs:103`) rejects any source lacking `Some(MediaExtent::Pages { .. })`, breaking every PDF ingested via `mneme ingest --retain-pdf`.
   - `ingestcmd.rs:78-85` still rejects `--convert epub|both` (`"pending #88"`) and silently ignores `--convert adoc` even though `pagescmd::convert::convert_source` is on `main`. Re-running `ingest --retain-pdf` on a previously metadata-only paper (`ingestcmd.rs:196, 339`) skips updating `:pdf-source:` in the existing `.adoc` file.
2. **`mneme code` tombstoning, stdin, proposal-review, and doc-ref bugs:**
   - `crates/mneme-cli/src/codecmd.rs:796-808` guards `selectors.push(...)` with `if selectors.is_empty()`, dropping `N-1` tombstoned selectors from `RetentionCommit::selectors`.
   - `codecmd.rs:886, 893-901 -> 838` drains stdin (`-`) before dispatching `OracleFormat::Vein` to `run_import_clones`, which reads EOF on the second read.
   - `codecmd/oracle.rs:542-583` vs `mneme-desktop/src/model/cluster.rs:2010-2080`: accepting/rejecting `ast_clone_of` edges in Cluster Explorer revises only the `Relation`, leaving companion `Proposal` records permanently `proposed`.
   - `codecmd.rs:648-650, 972-1090` never tombstones removed backticked symbol refs when docs are edited and ignores notes outside the code scope (`user:*`).
3. **Full-blob reads & read-write handles on read-only paths:**
   - `minercmd.rs:418-445` and `mneme-desktop/src/model/cluster.rs:1948` (`read_retained_span_excerpt`) read entire blobs instead of calling framing-aware `workspace.verify_span_range`.
   - `ViewReader::read_only_workspace` (`cluster.rs:309-318`), `preview/queries.rs:70`, `agentcmd/datalog_repl.rs:427`, `synccmd.rs:782, 789, 829` (`sync status` even creates `identity.key` on disk!), and read-only CLI commands (`entitycmd`, `workspacecmd`, `documentcmd`, `gwcmd`, `datalogcmd`) still open read-write workspace handles instead of `open_read_only[_with_cache]`.
   - `codecmd.rs:301, 842, 923`, `ingestcmd.rs:159`, and `relationscmd.rs:48` still call `workspace.snapshot()` instead of `#89`'s indexed SQLite metadata projection (`query_entities` / `query_documents`).

# What Changes

- Populate `MediaExtent::Pages` on PDF ingest (or admit `application/pdf` originals cleanly in `page_original`), wire `ingest --convert adoc|epub|both` directly to `pagescmd::convert::convert_source`, and update `:pdf-source:` on `--retain-pdf` re-ingest.
- Fix `codecmd.rs` tombstoning `selectors`, single-pass stdin reading for `vein` auto-detection, companion `Proposal` revision updates on Cluster Explorer accept/reject, doc-ref tombstoning across scopes, and SQLite metadata projection lookups.
- Switch all read-only paths (`cluster.rs`, `preview/queries.rs`, `datalog_repl.rs`, `sync status`/`serve`, read-only CLI subcommands) to `open_read_only[_with_cache]` (making `sync status` strictly side-effect-free), and wire `minercmd.rs` + `cluster.rs` to framing-aware `verify_span_range`.
