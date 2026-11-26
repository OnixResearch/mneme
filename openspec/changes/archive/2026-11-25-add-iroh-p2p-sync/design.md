## Context

Mneme's SQLite ledger, parent-revision chain, idempotency keys, retention barriers, and `verify_workspace` scrub (#95) remain the sole source of truth. `iroh-docs` is explicitly excluded as a ledger replacement.

## Decisions

1. **Dedicated `mneme-sync` crate in `mneme-core`**: Isolates `iroh`, `iroh-blobs`, `iroh-gossip`, `iroh-mdns-address-lookup`, `iroh-mainline-address-lookup`, and Tokio async transport from synchronous `mneme-store` and pure `mneme-kernel`.
2. **Deny-by-default ALPN allowlist**: `AllowlistedProtocol<P>` inspects `Connection::remote_id()` on every incoming `iroh-blobs`, `iroh-gossip`, and `/mneme/sync/1` connection and rejects non-allowlisted peers before protocol parsing; `SyncNode::pull_scope` and `VaultGossipTopic::next_announcement` also enforce `PeerAllowlist` and per-peer `ScopeAllowance`.
3. **Threat model & bounds**:
   - Peer authorization: explicit Ed25519 `EndpointId` allowlist; mDNS/DHT resolve addresses only and never add entries to `PeerAllowlist`.
   - Replay / rollback protection: `portability::ingest_into` requires existing destination histories to be an exact prefix of the pulled bundle, rejects conflicting or partial batches fail-closed, and uses scoped idempotency keys (`iroh-sync:commit:<rev>:<seq>`); `SyncState` receipts enable fast idempotent re-pull verification.
   - Bounded transfers: control messages bounded to `MAX_CONTROL_MESSAGE_BYTES` (1 MiB), gossip frames bounded to `MAX_GOSSIP_MESSAGE_BYTES` (4 KiB), and portable bundles bounded to `MAX_SYNC_BUNDLE_BYTES` (`MAX_PORTABLE_ARCHIVE_BYTES`).
   - Fail-closed verification: pulled bundles are verified by Bao streaming (`iroh-blobs`), Mneme `ArchiveReader::verify` (SHA-256 trailer + canonical Preserves manifest + blob digests), `Workspace::commit`/`portability::restore`, and `verify_workspace(VerifyMode::Full)`.
4. **Offline-first LAN defaults**: `mneme sync serve` and `mneme sync pull` default to `DiscoveryMode::MdnsOnly` with `RelayMode::Disabled`, requiring zero internet or relay servers on LAN, while supporting `OfflineLoopback` for deterministic tests and `MdnsAndDht` for WAN discovery.
