# Design: Unify Zero-Rehash `iroh-blobs`, Federated/MCP Reasoning, & CLI Ergonomics

## 1. Zero-Rehash Disk-Backed `iroh-blobs` Adapter (`mneme-sync`)
- Implement a read-only disk-backed `iroh-blobs` store adapter (or `FsStore` with external reference import) that maps BLAKE3 `iroh_blobs::Hash` directly to `blobs/blake3/<ab>/<hex>` and existing `BlockSize(4)` `.obao4` sidecars (`mneme-store/src/outboard.rs`), eliminating RAM duplication and double-hashing on publish and streaming downloads into `staging/` under hard byte limits (`MAX_SYNC_BUNDLE_BYTES` / per-blob `byte_length`).

## 2. Full Epistemic & Why-Not Parity Across `irpc`, CLI, & MCP
- **`mneme-api/src/federation`:** Extend `RemoteQueryRow`, `RemoteDerivation`, and `RemotePremise` with `epistemic`, carry `at`/`incomplete_extents`/`coverage` in `EvaluateDatalog`, and add an `ExplainMissing` RPC method.
- **CLI `memory explain-missing`:** Wire `--attach`, `RemoteAttachOptions`, and JSON `"vaults"` metadata through `datalogcmd.rs`.
- **MCP `mneme agent mcp`:**
  - Emit `"epistemic"` on rows and supports in `mneme_datalog_repl` (`agentcmd/datalog_repl.rs:641-650`) and add `"explain_missing"` as a REPL action.
  - Expose typed read/proposal MCP tools for Global-Workspace (`workspace_query`, `propose_consolidation`, `review_consolidation`) and `#89` SQLite metadata (`entity_find`, `document_list`).
- **Inline AsciiDoc `code-analysis`:** Register the `#136` `code-analysis` standing rule bundle in `mneme-core/crates/mneme-doc/src/datalog.rs:217-269` so architecture `.adoc` notes can embed live `[mneme-query]` blocks over `blast_radius`, `untested_public_api`, and `dependency_cycle`.

## 3. CLI & Process Hygiene Normalization
- Split `record show` cleanly (e.g., `mneme record show <FILE>` vs `mneme workspace record <ROOT> <RECORD_ID>` while keeping a deprecated compatibility path if needed).
- Standardize Iroh flags (`--identity`, `--no-relay`, `--peer-addr <NODE_ID=IP:PORT>`) across `memory serve`, `memory query`/`prove`, `memory explain-missing`, and `sync` commands.
- Replace `println!` with `write_stdout` and add `SIGTERM` graceful shutdown to `synccmd.rs:877-885`; update `workspace verify --quick` help text (`main.rs:626`) to mention BLAKE3, `bao-tree`, and legacy SHA-256; document JSON casing policy and align new commands to `camelCase` where non-breaking.

## Verification Plan
- `mneme-sync` test: serving a multi-MiB BLAKE3 blob with existing `.obao4` sidecar transfers without re-hashing or loading the whole blob into `MemStore`.
- `mneme-api` + `mneme-cli` tests: remote `irpc` `EvaluateDatalog` preserves `Proposed` epistemic status; `memory explain-missing --attach` and MCP `mneme_datalog_repl` (`explain_missing` + `epistemic`) + new MCP Global-Workspace/metadata tools pass.
- `mneme-doc` test: inline `[mneme-query, bundle=code-analysis]` renders `blast_radius` / `untested_public_api` rows.
