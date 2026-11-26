# Change: Offline-revocable convergent capabilities (RCAN / Keyhive concap / BEC) for Iroh sync

## Why

The initial Iroh P2P sync baseline (`add-iroh-p2p-sync`) relies on a static per-vault Ed25519 NodeId allowlist (`PeerAllowlist`), which provides all-or-nothing access with manual out-of-band removal. Distributed peers and delegated readers/sync clients need offline-verifiable, attenuated capability delegation chains (`ReadOnly`, `SyncPull`, `SyncPush`) bound to Ed25519 `EndpointId`s and deterministic CRDT-style revocation tombstones that converge offline without centralized coordination.

## What Changes

- Add `capability` module in `mneme-sync` (`mneme-core`) implementing:
  - Ed25519-signed capability delegation chains (`CapabilityToken`, `CapabilityLink`) bound to `vault_id`, `issuer`, `subject` (`EndpointId`), `CapabilityScope` (`scope:*` wildcard or explicit `ScopeId`s), `CapabilityAuthority` (`ReadOnly < SyncPull < SyncPush`), explicit validity window (`issued_at_secs`, `expires_at_secs`), and bounded `remaining_depth` (`<= MAX_DELEGATION_DEPTH`), with strict monotonic attenuation checks and fail-closed CSPRNG (`getrandom`) link identifiers.
  - Deterministic grow-only CRDT revocation set (`RevocationSet`, `SharedRevocationSet`) over Ed25519-signed `RevocationTombstone`s with atomic signature-verified merge and causal ancestor revocation checks.
  - Offline verification (`verify_capability`) and live ALPN enforcement (`CapabilityProtocol`, `SyncControlHandler`, `SharedCapabilityLeases`) across `/mneme/sync/1`, `iroh-blobs`, and `iroh-gossip`.
- Wire `mneme sync cap grant|delegate|revoke|list|merge-revocations` and `mneme sync pull --cap` in `mneme-cli`, plus subprocess CLI tests (`crates/mneme-cli/tests/sync.rs`).

## Capabilities

### New Capabilities

- `convergent-capabilities`: Offline-verifiable attenuated Ed25519 capability delegation chains and CRDT revocation tombstones for Iroh sync.

### Modified Capabilities

None. Builds on `iroh-p2p-sync`.

## Impact

- Affected specs: `convergent-capabilities`
- Affected crates: `mneme-sync` (in `mneme-core`), `mneme-cli` (in `mneme`)
- Kernel invariance: `mneme-kernel` and `proofs/kernel` remain untouched.
