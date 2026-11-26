# Design: Harden Sync, Federation, & External Miner Security Boundaries

## 1. Per-Scope & Vault-Bound Authorization (`mneme-sync` + `mneme-api/src/federation`)

- **Shared `VaultAuthorizer`:** Unify `mneme-sync` and `mneme-api/src/federation` around a live-reloadable (`RwLock`) authorizer supporting both allowlists and `concap` capability tokens, enforcing `(peer, vault_id, scope, authority)` on every control RPC, gossip topic, blob fetch, and `irpc` call.
- **Scope-Isolated `iroh-blobs` Access:** Replace the open single-`MemStore` handler with a custom scope-checked request handler (or per-scope blob set) that verifies the requested `iroh_blobs::Hash` belongs to an active blob/bundle authorized for the peer's `(vault_id, scope)` lease.
- **Vault-Bound Lease Recording & Eviction:** `PushHead` and `SyncRevocations` validate tokens strictly against the server's configured `vault_id`(s) (never caller-supplied arbitrary `vault_id`), store `vault_id` on every lease, check `lease.vault_id` in `permits_authority` / `permits_scope`, and enforce per-peer caps + TTL/revocation eviction on `SharedCapabilityLeases`.
- **Clock-Skew & Issued-At Validation:** Reject tokens with `issued_at_secs > now_secs + MAX_CLOCK_SKEW_SECS` and document bounded skew tolerance.

## 2. Revocation CRDT, Gossip, & Transport DoS Hardening

- **Trusted Revoker Gate & Bounded Sync:** Accept `RevocationTombstone`s only when signed by a root in `trusted_roots` or an issuer recorded in a verified delegation chain; cap total tombstones in memory/disk and paginate/delta-sync revocations so replies can never breach `MAX_CONTROL_MESSAGE_BYTES`.
- **Signed Gossip & Anti-Rollback:** Sign `HeadAnnouncement` with the originating node's Ed25519 key (allowing verified multi-hop gossip) and track monotonic `seq` per `(vault_id, scope, origin)` so stale/replayed pushes are ignored.
- **Bounded Network & Blocking I/O:** Add per-stream timeouts, connection/blocking-task `Semaphore`s, early peer-ID rejection before 1 MiB JSON reads in `SyncControlHandler::accept`, streaming `max_bytes` enforcement during `iroh-blobs` fetch and `FetchPinnedSnapshot`, $O(1)$ atomic `QueryHead` (reading ledger head metadata directly without loading full `snapshot_at`), and client-side `envelope.scope == *scope` + `manifest_digest` verification in `federation/client.rs`.
- **Safe Working-File Inspection:** Replace `std::fs::read(&target)` in `portability/ingest.rs:714` with `payload::inspect_working_file`.

## 3. External Miner `filePath` Containment

- Require explicit `--allow-file-root <DIR>` (defaulting to workspace working/attachment roots only) when running `mneme miner run`.
- Canonicalize candidate `filePath` blobs, reject paths escaping allowed roots, open with `O_NOFOLLOW | O_NONBLOCK` (refusing symlinks, FIFOs, device nodes), count streamed file sizes against `limits.max_bytes`, replace `debug_assert_eq!` in `requests.rs:105` with a `StoreError` on concurrent mutation, and verify quoted spans via seek + bounded read (or framing-aware `verify_span_range`).

## Verification Plan

- Security regression tests in `mneme-sync`, `mneme-api`, `mneme-store`, and `mneme-cli`:
  - Peer with `scope:A` `SyncPull` lease fails closed when requesting a hash from `scope:B`.
  - Forged/cross-vault `PushHead` & `SyncRevocations` cannot poison leases; untrusted-key tombstone flood is rejected without growing `RevocationSet`.
  - Rollback `PushHead` with lower `seq` is rejected; oversized blob download aborts before exceeding budget.
  - `irpc` federation enforces per-scope `concap` tokens, live revocation, `max_bytes`, and rejects cross-scope/tampered remote records on the client.
  - External miner `filePath` pointing to `/etc/passwd`, symlink outside root, FIFO, or oversized file fails closed.
