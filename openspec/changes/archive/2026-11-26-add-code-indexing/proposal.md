# Add first-class code indexing and Datalog code analysis

## Why

Issue [#136](https://github.com/OnixResearch/mneme/issues/136) adds verifiable, multi-language code knowledge graph ingestion and analysis to Mneme, binding git revisions, immutable source blobs, Tree-sitter/SCIP symbol entities with exact byte-span provenance, incremental `git diff` updates with deleted-file tombstoning, read-only `vein`/compiler/test/linter oracle adapters, and a standing Datalog analysis bundle.

## What Changes

- Add `mneme code index <VAULT_ROOT> <REPO_ROOT>`: walks git-tracked files at a pinned `git_rev` (excluding `.gitignore`d untracked files), commits immutable source blobs and `SourceRevision` records, extracts symbol `Entity` records (`file`, `module`, `fn`, `struct`, `trait`, `enum`, `type`, `test`) with exact inclusive `SourceSpan` byte provenance, and emits `Relation` records (`defines`, `imports`, `calls`, `implements`, `tests`, `in_file`, `in_repo`, `exports`) via Tree-sitter for Rust, TypeScript/TSX/JavaScript, Python, and Nix (plus optional `--scip` JSON import).
- Support incremental re-indexing via `git diff <prev_rev>..<new_rev>` with `RetentionCommit` tombstoning of deleted files, removed symbols, and dangling relations, while remaining idempotent on replay.
- Add `mneme code import-clones` and `mneme code ingest-oracle` for read-only ingest of `vein` clone JSON (strictly as `proposed` `ast_clone_of` relations and `Proposal` records, never silently promoted) and `cargo test --message-format=json`, `cargo-octet` JSON, and `just proofs` JSON receipts as `oracle_verdict` `Episode` + `Entity` + `Relation` records.
- Check in `examples/code-analysis-rules.json` deriving `blast_radius`, `untested_public_api`, `dependency_cycle`, `cross_repo_clone`, and `stale_doc_ref` within default Datalog work budgets.

## Capabilities

### New Capabilities

- `code-indexing`: Tree-sitter and optional SCIP code graph ingestion, incremental `git diff` tombstoning, `vein`/oracle receipt adapters, and standing Datalog code-analysis rules.

### Modified Capabilities

None.

## Dependencies

- `add-canonical-workspace`
- `add-preserves-record-model`
- `add-datalog-views`
- `add-retention-and-retraction`
- `add-asciidoc-documents`

## Impact

Application crate `mneme-cli`, checked-in rule bundle `examples/code-analysis-rules.json`, and offline integration fixtures in `crates/mneme-cli/tests/code_indexing.rs`. `mneme-core` and `mneme-kernel` remain untouched. Registered in [docs/experiments.json](../../../../docs/experiments.json).
