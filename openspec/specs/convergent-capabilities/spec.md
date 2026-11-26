# convergent-capabilities Specification

## Purpose

Offline-verifiable, monotonically attenuated Ed25519 capability delegation chains (`concap` / RCAN) and deterministic CRDT revocation tombstones (Byzantine Eventual Consistency) for `mneme-sync` and `mneme sync cap`.

## Requirements

### Requirement: Signed attenuated offline-verifiable capability delegation chains

`mneme-sync` SHALL represent sync authorization using Ed25519-signed capability chains (`CapabilityToken`) bound to `vault_id`, `EndpointId`s, `CapabilityScope` (`scope:*` or explicit `ScopeId`s), `CapabilityAuthority` (`ReadOnly < SyncPull < SyncPush`), validity timestamps, and bounded `remaining_depth`, using a fail-closed CSPRNG for link identifiers and failing closed on any escalation, presenter mismatch, untrusted root, or invalid signature.

#### Scenario: Valid delegated read-only and pull capabilities succeed while escalations fail closed

- **GIVEN** a root capability (`SyncPush`, `scope:*`) delegated to `SyncPull` (`project:cedar`) and further attenuated to `ReadOnly` (`project:cedar`)
- **WHEN** the `ReadOnly` delegate queries vault head metadata, the `SyncPull` delegate pulls the scope, and either delegate attempts to escalate scope/authority/expiry or present the token from an unmatching `EndpointId`
- **THEN** the `ReadOnly` head query and `SyncPull` workspace pull succeed and pass `verify_workspace`, while `ReadOnly` blob pull and all escalation, tampering, expiry, and presenter-mismatch attempts fail closed.

### Requirement: Deterministic CRDT revocation tombstones with causal ancestor blocking

`mneme-sync` SHALL maintain a grow-only CRDT `RevocationSet` of Ed25519-signed `RevocationTombstone`s that merges deterministically (commutatively, associatively, and idempotently) after verifying every tombstone signature atomically, and SHALL enforce causal revocation across delegation chains so revoking any ancestor link by an authorized issuer or trusted root blocks all descendant capabilities and active leases.

#### Scenario: Offline revocation converges deterministically and blocks subsequent sync and query

- **GIVEN** a delegated capability chain where an authorized issuer signs a `RevocationTombstone` targeting an ancestor link offline
- **WHEN** peers merge the revocation set in arbitrary order (via `RevocationSet::merge`, `sync_revocations`, or `mneme sync cap merge-revocations`)
- **THEN** all peers converge to an identical `RevocationSet` and immediately refuse subsequent head queries, blob pulls, and head pushes for the revoked link and all derived child tokens.

### Requirement: CLI capability lifecycle management

`mneme-cli` SHALL expose `mneme sync cap grant`, `mneme sync cap delegate`, `mneme sync cap revoke`, `mneme sync cap list`, and `mneme sync cap merge-revocations`, along with `mneme sync pull --cap`, backed by `capabilities.json` and `revocations.json` in the sync state directory.

#### Scenario: CLI grant, delegate, pull, revoke, and merge-revocations workflow

- **GIVEN** initialized source and peer workspaces without static `PeerAllowlist` entries
- **WHEN** the source runs `mneme sync cap grant`, an intermediate peer runs `mneme sync cap delegate`, the leaf peer runs `mneme sync pull --cap`, and the source subsequently runs `mneme sync cap revoke`
- **THEN** the delegated `sync-pull` pull restores and verifies the workspace, `read-only` pull and escalation delegations fail closed, and subsequent pulls fail closed once the revocation tombstone is active.
