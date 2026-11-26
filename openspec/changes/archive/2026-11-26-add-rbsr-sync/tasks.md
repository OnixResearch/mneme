## 1. Engine (`mneme-core`)

- [x] 1.1 Add `portability::ingest_delta` and `portability::read_archive_manifest` to `mneme-store` for verified incremental delta ingestion without transferring unchanged blobs.
- [x] 1.2 Implement deterministic `rbsr` engine in `crates/mneme-sync/src/rbsr/mod.rs` with BLAKE3 range fingerprints, bounded depth/frames, and fail-closed range validation.
- [x] 1.3 Integrate `RbsrReconcile` and `FetchDeltaMetadata` into `/mneme/sync/1` and `SyncNode::pull_scope` while keeping `GetVaultHead` $O(1)$ and preserving Ed25519 allowlist + `verify_workspace(Full)` invariants.
- [x] 1.4 Add unit and loopback integration tests for 1,000+ item vaults differing by 5 items, empty-diff, disjoint sets, and malformed-range fail-closed rejection.

## 2. App (`mneme`)

- [x] 2.1 Sync all five `mneme-core` pin files (`Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`) and surface RBSR telemetry in `mneme sync pull`.
- [x] 2.2 Add incremental delta sync subprocess test in `crates/mneme-cli/tests/sync.rs` and verify `just check`, `verify-core-dependency.mjs checks`, `cargo-octet`, and `mneme-cli` sync tests.
