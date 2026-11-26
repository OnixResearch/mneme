# Tasks: add-code-indexing

## 1. Code Indexer and Incremental Git Diff

- [x] 1.1 Implement `mneme code index <VAULT_ROOT> <REPO_ROOT>` with read-only git tree/diff helpers and Tree-sitter extractors for Rust, TypeScript/JavaScript, Python, and Nix plus optional SCIP JSON overlay.
- [x] 1.2 Commit immutable source blobs, `SourceRevision`, symbol `Entity` records with inclusive `SourceSpan` provenance, and `Relation` records (`defines`, `imports`, `calls`, `implements`, `tests`, `in_file`, `in_repo`, `exports`).
- [x] 1.3 Support incremental `git diff <prev_rev>..<new_rev>` updates, idempotent replay, and `RetentionCommit` tombstoning of deleted files, removed symbols, and dangling relations.

## 2. Clone and Oracle Adapters

- [x] 2.1 Implement `mneme code import-clones` and `mneme code ingest-oracle` for `vein` clone JSON (`proposed` `ast_clone_of` + `Proposal`, never silently promoted).
- [x] 2.2 Implement read-only `cargo test --message-format=json`, `cargo-octet` JSON, and `just proofs` JSON ingest into `oracle_verdict` `Episode`, `Entity`, and `Relation` records.

## 3. Standing Datalog Rules and Verification

- [x] 3.1 Check in `examples/code-analysis-rules.json` deriving `blast_radius`, `untested_public_api`, `dependency_cycle`, `cross_repo_clone`, and `stale_doc_ref` within default budgets.
- [x] 3.2 Add offline deterministic fixture tests in `crates/mneme-cli/tests/code_indexing.rs` and verify `just check`, workspace tests, clippy, and `cargo-octet`.
