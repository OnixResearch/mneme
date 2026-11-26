# Why

Even after fixing individual P0 bugs, three architectural unification seams remain between `mneme-core` and `mneme-cli` after merging 48 PRs:

1. **Zero-rehash disk-backed `iroh-blobs` bridge (`Storage B1`):** `mneme-sync/src/node.rs:204, 231` and `bundle.rs:63-85, 132-151` currently use an in-memory `iroh_blobs::store::mem::MemStore`, copying `.mneme` bundles and every source blob into RAM and re-hashing every blob with BLAKE3 instead of serving directly from `blobs/blake3/<ab>/<hex>` + `.obao4` sidecars (`#125`).
2. **MCP & federated reasoning parity (`Logic B1/B3`, `Integration #6`):**
   - Remote `irpc` `EvaluateDatalog` (`mneme-api/src/federation/protocol.rs:251-297`, `server.rs:763-855`) strips `epistemic` provenance (plus `sources`, `canonical_roots`, `temporal_parameters`, `coverage`, `at`, `incomplete_extents`) and lacks an `ExplainMissing` RPC.
   - `mneme memory explain-missing` (`main.rs:442-469`, `datalogcmd.rs:54-83, 420-442`) omits `--attach`, `RemoteAttachOptions`, and JSON `"vaults"`, even though `Service::explain_missing_build` already supports federated builds.
   - `mneme agent mcp` (`agentcmd.rs:412-447`, `agentcmd/datalog_repl.rs:641-650`) omits `"epistemic"` on REPL rows/supports and does not yet expose `explain_missing`, Global-Workspace (`workspace_query`, `propose_consolidation`, `review_consolidation`), indexed metadata (`entity_find`, `document_list`), or `code-analysis` standing rules in `mneme-doc/src/datalog.rs:217-269`.
3. **CLI ergonomics & schema consistency (`Integration B1–B3`):**
   - `mneme record show` (`main.rs:665-670, 1117-1155`) is awkwardly overloaded from the `#89`/`#91` merge (positional `target` switches between tagged-JSON file summary and workspace record lookup).
   - `--attach`, `--peer-addr`, Iroh flags (`--iroh-identity`/`--identity`, `--iroh-no-relay`/`--no-relay`), `--actor`, `--idempotency-key`/`--job-key`, and JSON output casing (`camelCase` vs `snake_case` in `ingestcmd.rs` vs `kebab-case` in `pagescmd.rs`) vary across subcommands.
   - `synccmd.rs:877, 885` (`sync serve`) uses `println!` (broken-pipe panic) and omits `SIGTERM` handling; `main.rs:626` (`workspace verify --quick`) still mentions `"SHA-256"` only.

# What Changes

- Replace `MemStore` in `mneme-sync` with a disk-backed, zero-rehash `iroh-blobs` adapter serving directly from `blobs/blake3/` + `.obao4` sidecars with streaming download byte bounds.
- Propagate `epistemic` + `coverage` + `at` + `ExplainMissing` across `irpc` federation (`mneme-api`), wire `--attach` into `memory explain-missing`, expose `"epistemic"`, `explain_missing`, Global-Workspace, and indexed metadata tools over `mneme agent mcp`, and register `code-analysis` in `mneme-doc/src/datalog.rs`.
- Normalize CLI ergonomics: clean up `record show` overloading (preserving backward-compatible alias/flag), unify Iroh/`--attach`/`--peer-addr`/`--actor` conventions, add `SIGTERM` + `write_stdout` to `sync serve`, and update stale help text.
