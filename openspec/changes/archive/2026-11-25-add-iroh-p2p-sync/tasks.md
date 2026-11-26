## 1. Engine (`mneme-core`)

- [x] 1.1 Add `Workspace::head_revision_digest` and `portability::ingest_into` to `mneme-store` for verified incremental/idempotent bundle ingest.
- [x] 1.2 Create `crates/mneme-sync` implementing `PeerAllowlist`/`SharedAllowlist`, `AllowlistedProtocol` + `/mneme/sync/1`, `iroh-blobs` verified bundle/blob export & pull, `iroh-mdns-address-lookup` + `iroh-mainline-address-lookup` discovery, and `iroh-gossip` head-revision announcements.
- [x] 1.3 Add deterministic loopback integration tests in `crates/mneme-sync/tests/sync.rs` covering two-peer sync + `verify_workspace`, allowlist refusal, idempotent re-pull, incremental update, gossip-triggered pull, and fail-closed corruption/conflict rejection.

## 2. App (`mneme`)

- [x] 2.1 Sync all five `mneme-core` pin files (`Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`) and wire `mneme sync` subcommands in `mneme-cli`.
- [x] 2.2 Add CLI subprocess tests (`crates/mneme-cli/tests/sync.rs`) and verify `just check`, `cargo-octet`, and `mneme-cli` sync tests.
