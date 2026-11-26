## 1. Engine (`mneme-core`)

- [x] 1.1 Implement `crates/mneme-sync/src/capability/mod.rs` with Ed25519-signed `CapabilityToken`/`CapabilityLink` chains, `CapabilityAuthority` (`ReadOnly | SyncPull | SyncPush`), `CapabilityScope` (`scope:*` or explicit `ScopeId`s), bounded delegation depth, strict attenuation verification, fail-closed CSPRNG IDs, and deterministic `RevocationSet` CRDT merge/persistence.
- [x] 1.2 Enforce capability verification, lease authority checks, and causal revocation across `SyncControlHandler`, `CapabilityProtocol` (`iroh-blobs`, `iroh-gossip`), and `SyncNode` (`fetch_vault_head_with_capability`, `pull_scope_with_capability`, `push_head_with_capability`, `sync_revocations`).
- [x] 1.3 Add deterministic integration tests in `crates/mneme-sync/tests/sync.rs` covering delegated `ReadOnly`/`SyncPull`/`SyncPush` capabilities, escalation/tampering/expiry failures, and deterministic offline/online CRDT revocation convergence.

## 2. App (`mneme`)

- [x] 2.1 Sync all five `mneme-core` pin files (`Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`) and wire `mneme sync cap grant|delegate|revoke|list|merge-revocations` plus `mneme sync pull --cap` in `mneme-cli`.
- [x] 2.2 Add CLI subprocess tests (`crates/mneme-cli/tests/sync.rs`) and verify `just check`, `verify-core-dependency.mjs checks`, `cargo-octet`, and `mneme-cli` sync tests.
