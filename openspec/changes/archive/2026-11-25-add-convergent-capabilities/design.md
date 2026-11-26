## Context

Building on `iroh-p2p-sync`, `mneme-sync` adds Keyhive `concap` / RCAN-style delegated capabilities and Byzantine Eventual Consistency (BEC) CRDT revocation while preserving `PeerAllowlist` compatibility and Mneme's fail-closed ledger invariants.

## Decisions

1. **Canonical Domain-Separated Ed25519 Signing**: Each `CapabilityLink` and `RevocationTombstone` is signed over a length-prefixed, domain-separated binary encoding (`mneme.sync.cap.link.v1` / `mneme.sync.cap.revocation.v1`) using `iroh::SecretKey::sign` and verified strictly via `iroh::EndpointId::verify`, independent of JSON whitespace or field formatting.
2. **Monotonic Attenuation Lattice**:
   - `CapabilityAuthority`: `ReadOnly < SyncPull < SyncPush`.
   - `CapabilityScope`: `Wildcard` (`scope:*`) may attenuate to `Wildcard` or a non-empty `Scopes(BTreeSet<String>)`; `Scopes(P)` may only attenuate to a non-empty subset `Scopes(C) ⊆ P`.
   - Expiration (`expires_at_secs`) and `remaining_depth` are strictly non-increasing across every delegation hop (`child.expires_at_secs <= parent.expires_at_secs`, `child.remaining_depth < parent.remaining_depth`).
3. **Grow-Only CRDT Revocation (`RevocationSet`)**: `RevocationSet` is a `BTreeMap<TombstoneId, RevocationTombstone>` join-semilattice. `merge` verifies every incoming Ed25519 signature atomically before mutating state and rejects `TombstoneId` equivocation. At authorization time, a link `L_i` is revoked if any tombstone targeting `L_i` is signed by a key in `trusted_roots ∪ {L_0.issuer, ..., L_i.issuer}`; revoking any ancestor link causally revokes all descendant links.
4. **Live ALPN & Lease Re-Verification**: `SyncControlHandler` verifies `CapabilityToken`s against an explicit injected `Clock` (never ambient wall clock) and `SharedRevocationSet`, recording `SharedCapabilityLeases` bounded by `verified.authority`. `CapabilityProtocol` on `iroh-blobs` and `iroh-gossip` re-checks active leases against `SharedRevocationSet` and `Clock` on every connection, blocking `ReadOnly` tokens from blob pulls and immediately blocking revoked leases.
