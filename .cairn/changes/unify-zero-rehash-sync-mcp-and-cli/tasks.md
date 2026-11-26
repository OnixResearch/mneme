# Tasks

## Phase 1 — Zero-Rehash Disk-Backed `iroh-blobs` (`mneme-sync`)
- [ ] Replace `MemStore` in `mneme-sync/src/node.rs` & `bundle.rs` with a disk-backed adapter reusing `blobs/blake3/<ab>/<hex>` + `.obao4` sidecars directly and streaming downloads into `staging/` under hard byte budgets.

## Phase 2 — Federated, MCP, & Inline-Doc Reasoning Parity
- [ ] Propagate `epistemic`, `coverage`, `at`, and `incomplete_extents` through `mneme-api/src/federation/{protocol,server,client}.rs` and add an `ExplainMissing` RPC.
- [ ] Wire `--attach`, `RemoteAttachOptions`, and JSON `"vaults"` into `mneme memory explain-missing` (`main.rs:442-469`, `datalogcmd.rs`).
- [ ] Emit `"epistemic"` and add `explain_missing` in MCP `mneme_datalog_repl` (`agentcmd/datalog_repl.rs`), and expose typed MCP tools for Global-Workspace (`workspace_query`, `propose_consolidation`, `review_consolidation`) and indexed metadata (`entity_find`, `document_list`).
- [ ] Register the `#136` `code-analysis` standing rule bundle in `mneme-core/crates/mneme-doc/src/datalog.rs:217-269`.

## Phase 3 — CLI Normalization & Verification
- [ ] Clean up `record show` overloading, unify Iroh/`--attach`/`--peer-addr`/`--actor` flags, switch `sync serve` (`synccmd.rs:877-885`) to `write_stdout` + `SIGTERM`, and update `workspace verify --quick` help text (`main.rs:626`).
- [ ] Add integration tests across `mneme-sync`, `mneme-api`, `mneme-doc`, and `mneme-cli` and verify all core & app gates pass.
