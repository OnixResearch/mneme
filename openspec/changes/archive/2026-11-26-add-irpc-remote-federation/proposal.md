# Why

Local multi-vault federation (`add-vault-federation`) enables read-only cross-vault Datalog and Prolog queries when all attached vaults reside on the same filesystem. Distributed Mneme workflows across workstations and devices (such as `aspen3` and `britton-desktop`) need the same strictly read-only, revision-pinned, provenance-preserving federation over authenticated peer-to-peer QUIC without copying remote SQLite ledgers or introducing centralized servers.

# What Changes

- Define a strictly read-only, revision-pinned `irpc` protocol (`VaultFederationProtocol`: `QueryHead`, `QueryMetadata`, `FetchPinnedSnapshot`, `EvaluateDatalog`) in `mneme-api::federation`, supporting in-memory loopback, mTLS Ed25519 Quinn (`noq`), and Iroh transports with one typed RPC surface.
- Enforce an explicit deny-by-default Ed25519 `PeerAllowlist`, scope isolation (`mneme_kernel::isolation::record_visible`), eligibility-generation barrier checks, and bounded work, row, time, and byte limits (`FederationLimits`) on every request.
- Extend `mneme-datalog::Service::build_federated_sources` and `mneme-api::ApiService::execute_federated_reason_with_sources` to accept pre-loaded validated `ExternalVaultView` snapshots alongside local `VaultAttachment`s while preserving `(alias, root, peer, requestedRevision, servedRevision)` metadata and originating vault `supports`.
- Wire `iroh://<node-id>[@<rev>]` `--attach` resolution and `mneme memory serve` into `mneme-cli`.

# Capabilities

## New Capabilities

- `irpc-federation`: Read-only, revision-pinned remote vault federation and query RPC over `irpc` across in-memory, Quinn, and Iroh transports.

## Modified Capabilities

None.

# Impact

Updates `mneme-datalog`, `mneme-prolog`, and `mneme-api` in `OnixResearch/mneme-core`, and `mneme-cli` in `OnixResearch/mneme`. `mneme-kernel` and existing local-only vault defaults remain untouched.

# Dependencies

- [Vault federation](../2026-11-25-add-vault-federation/proposal.md) (`add-vault-federation`): read-only multi-vault attachment, `vault_*` relations, and vault provenance.
- [Shared architecture](../../../../docs/architecture.md): authority, scope isolation, and read-only reasoning boundaries.
