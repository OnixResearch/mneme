# Why

Post-merge security audit of `mneme-core@f3b2653` and `mneme@73a3e41` revealed critical authorization, DoS, and local-file-exfiltration vulnerabilities across `mneme-sync`, `mneme-api/src/federation`, and external miner ingestion:

1. **`mneme-sync` cross-scope & cross-vault authorization bypass (`S3`):**
   - `CapabilityProtocol` (`mneme-sync/src/protocol.rs:488-494`, `node.rs:204, 245-254`, `capability/mod.rs:1153-1174`) gates `iroh-blobs` and `iroh-gossip` solely on `leases.permits_authority(remote, SyncPull, ...)` — ignoring `scope` and `vault_id`. Because all scopes share one `MemStore`, a peer holding a `SyncPull` token attenuated to `scope:A` can fetch any hash from `scope:B`.
   - `handle_push_head` (`protocol.rs:754-764`) and `verify_any_scope_read` (`854-890`) verify tokens against *caller-supplied* `vault_id` and insert live leases into `self.auth.leases`, which never checks `lease.vault_id`.
2. **`mneme-sync` unauthenticated revocation OOM/persistence DoS & transfer risks (`S3`, `S7`):**
   - Gossip and `SyncRevocations` (`node.rs:150-161`, `protocol.rs:797-809`, `capability/mod.rs:678-732`) accept arbitrary self-signed `RevocationTombstone`s from untrusted Ed25519 keys with no entry cap — allowing OOM and permanently breaking `RevocationSet::save()` (2 MiB cap) and `SyncRevocations` (1 MiB frame).
   - `SharedCapabilityLeases` (`capability/mod.rs:1138-1149`) never evicts expired/revoked entries and has no per-peer cap.
   - `pull_full_restore` / `download_delta_blobs` (`node.rs:786-787, 963-981`) do not cap downloaded bytes *during* `blobs.remote().fetch(...)`; `SyncControlHandler::accept` (`protocol.rs:971-1018`) reads up to 1 MiB before peer authentication with no timeout or concurrency semaphore; `HeadAnnouncement` is unsigned and `PushHead` lacks monotonic `seq` rollback protection; `capability/mod.rs:1431-1436` accepts future-dated `issued_at_secs` tokens; `portability/ingest.rs:714` uses raw `std::fs::read` instead of `payload::inspect_working_file`.
3. **External miner `filePath` arbitrary local file read & OOM (`S4`):**
   - `mneme-core/src/miner.rs:373-387, 578-594` has no path allowlist/containment or symlink refusal and excludes `FilePath` blobs from `limits.max_bytes`. `minercmd.rs:302-309, 452` + `requests.rs:88-115` follow symlinks (allowing a compromised miner to exfiltrate `~/.ssh/*` or `sync/identity.key`), panic in debug builds on concurrent file mutation (`debug_assert_eq!` at `requests.rs:105`), and buffer full files via `std::fs::read` when checking quotes.
4. **`irpc` remote federation AuthZ, DoS & integrity gaps (`S6`):**
   - `mneme-api/src/federation/server.rs:10-50, 159-353, 386-750` uses a static startup `PeerAllowlist` with no per-scope or `concap` authorization, spawns unbounded tasks/blocking threads, serializes full snapshots before enforcing `max_bytes`, and performs an $O(N)$ full snapshot load in `QueryHead`.
   - `mneme-api/src/federation/client.rs:362-436, 472-490` skips `envelope.scope == *scope` and `manifest_digest` verification on remote records.

# What Changes

- Enforce `(peer, vault_id, scope, authority)` on every `mneme-sync` and `irpc` federation request, bind `PushHead`/`SyncRevocations` to configured `vault_id`s, gate `iroh-blobs` per-scope hash sets (never exposing cross-scope hashes), and add bounded TTL eviction to `SharedCapabilityLeases`.
- Restrict `RevocationSet` ingestion to `trusted_roots`/authorized issuers with hard entry caps + RBSR/delta revocation sync; sign `HeadAnnouncement` with monotonic `seq` rollback checks; validate `issued_at_secs` with bounded clock-skew; add per-stream timeouts, concurrency semaphores, and in-flight download byte caps; use `payload::inspect_working_file` in `portability/ingest.rs:714`.
- Unify `mneme-api/src/federation` onto live-reloadable (`RwLock`) `concap` per-scope authorization, bounded concurrency & streaming `max_bytes` enforcement, $O(1)$ atomic `QueryHead`, and client-side `scope` + `manifest_digest` verification.
- Sandbox external miner `ValidatedBlob::FilePath` to explicit allowed roots with `O_NOFOLLOW | O_NONBLOCK`, enforce `limits.max_bytes` across streamed files, replace `debug_assert_eq!` with a fail-closed error, and verify quotes via bounded seek-and-read.
