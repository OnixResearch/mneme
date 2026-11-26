# Change: Add Iroh P2P BLAKE3 sync, LAN/DHT discovery, and head-revision gossip

## Why

With BLAKE3 as Mneme's default `ContentDigest` (#102) and read-only `mneme workspace verify` (#95), Mneme's immutable blobs share the same cryptographic primitive as `iroh-blobs` (Bao verified streaming). Users running `mneme` across `aspen3`, `britton-desktop`, laptops, and mobile devices need direct serverless P2P sync over LAN (mDNS, zero relay required) and optional DHT/relay without surrendering Mneme's SQLite ledger authority or commit/verification invariants.

## What Changes

- Add `mneme-sync` crate in `mneme-core` implementing:
  - Explicit deny-by-default Ed25519 `EndpointId` allowlist (`PeerAllowlist`, `SharedAllowlist`) wrapped around `iroh-blobs`, `iroh-gossip`, and `/mneme/sync/1` (`AllowlistedProtocol`), strictly separated from address discovery.
  - `iroh-blobs` Bao-verified BLAKE3 source-blob and portable revision-bundle export/pull (`export_scope_to_store`, `ingest_downloaded_archive`) backed by `mneme_store::portability::{restore, ingest_into}` and `verify_workspace(VerifyMode::Full)`.
  - `iroh-mdns-address-lookup` LAN discovery (offline-first, `RelayMode::Disabled` by default) plus optional `iroh-mainline-address-lookup` DHT and `OfflineLoopback` memory lookup.
  - `iroh-gossip` private-topic `(vault_id, head_revision_digest, seq)` head announcements (`HeadAnnouncement`, `VaultGossipTopic`, `pull_on_gossip`) that trigger verified pulls instead of mutating ledger state directly.
- Add `mneme_store::portability::ingest_into` and `Workspace::head_revision_digest` in `mneme-store` for verified idempotent and incremental bundle ingest into existing workspaces.
- Wire `mneme sync` subcommands (`identity`, `peer allow|revoke|list`, `status`, `serve`, `pull`) into `mneme-cli` with subprocess integration tests (`crates/mneme-cli/tests/sync.rs`).

## Capabilities

### New Capabilities

- `iroh-p2p-sync`: Allowlisted Iroh P2P BLAKE3 blob/bundle replication, LAN mDNS + optional DHT discovery, and private-topic head-revision gossip.

### Modified Capabilities

None. Builds on `add-workspace-verify` and `default-blake3-digest`.

## Impact

- Affected specs: `iroh-p2p-sync`
- Affected crates: `mneme-store`, `mneme-sync` (in `mneme-core`), `mneme-cli` (in `mneme`)
- Kernel invariance: `mneme-kernel` and `proofs/kernel` remain untouched.
