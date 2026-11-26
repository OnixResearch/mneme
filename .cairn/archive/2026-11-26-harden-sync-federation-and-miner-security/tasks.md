# Tasks

## Phase 1 — `mneme-sync` Scope/Vault AuthZ & Revocation Hardening
- [x] Enforce `(peer, vault_id, scope, authority)` across `CapabilityProtocol`, `iroh-blobs` request handling (per-scope hash authorization), and `iroh-gossip` (`protocol.rs:488-494`, `node.rs:204, 245-254`, `capability/mod.rs:1153-1192`).
- [x] Bind `handle_push_head` and `verify_any_scope_read` to configured server `vault_id`(s) and add per-peer caps + TTL/revocation eviction to `SharedCapabilityLeases`.
- [x] Restrict `RevocationSet` ingestion to `trusted_roots`/authorized issuers with hard entry caps and paginated/delta revocation sync (`node.rs:150-161`, `protocol.rs:797-809`, `capability/mod.rs:678-732`).
- [x] Sign `HeadAnnouncement`, enforce monotonic `seq` anti-rollback, validate `issued_at_secs` with bounded clock skew, add per-stream timeouts/concurrency limits/early auth in `SyncControlHandler`, enforce in-flight download byte caps in `node.rs`, and replace raw `std::fs::read` in `portability/ingest.rs:714` with `payload::inspect_working_file`.

## Phase 2 — `irpc` Remote Federation Hardening (`mneme-api/src/federation/`)
- [x] Wire live-reloadable (`RwLock`) per-scope `concap` authorization into `VaultFederationServer` (`server.rs:10-50, 220-242, 386-750`).
- [x] Add connection & `spawn_blocking` semaphores, streaming `max_bytes` enforcement before full snapshot serialization, and an $O(1)$ atomic `QueryHead` implementation (`server.rs:159-603`).
- [x] Enforce `envelope.scope == *scope` and `manifest_digest` verification in `federation/client.rs:362-490`.

## Phase 3 — External Miner `filePath` Sandboxing & Security Tests
- [x] Sandbox `ValidatedBlob::FilePath` in `miner.rs`, `minercmd.rs`, and `requests.rs`: canonical root containment, `O_NOFOLLOW | O_NONBLOCK`, count streamed bytes against `limits.max_bytes`, replace `debug_assert_eq!` at `requests.rs:105` with a fail-closed error, and remove unbounded `std::fs::read` at `minercmd.rs:452`.
- [x] Add security regression tests covering cross-scope exfiltration, cross-vault lease poisoning, untrusted tombstone flood, rollback push, `irpc` scope/manifest tampering, and miner path traversal/symlink/oversized-file refusal; verify all gates pass.
