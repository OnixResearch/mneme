# irpc-federation Specification

## Purpose

Expose strictly read-only, revision-pinned remote vault federation and query RPC over `irpc` (`n0-computer/irpc`) across in-memory, Quinn (`noq`), and Iroh transports while enforcing explicit Ed25519 peer allowlisting, bounded work/row/time/byte limits, scope isolation, and `--attach <ALIAS>=iroh://<NODE_ID>[@<REVISION>]` federation with originating vault provenance.

## ADDED Requirements

### Requirement: Read-only revision-pinned irpc federation protocol

The engine SHALL expose a strictly read-only, revision-pinned `irpc` protocol (`QueryHead`, `QueryMetadata`, `FetchPinnedSnapshot`, `EvaluateDatalog`) over in-memory, Quinn (`noq`), and Iroh transports with no mutation operations. Requests SHALL authenticate Ed25519 peers via a deny-by-default allowlist, isolate snapshots to the authorized scope, check eligibility barriers, and enforce bounded work, row, time, and byte limits.

#### Scenario: Uniform typed protocol across in-memory, Quinn, and Iroh transports

- **GIVEN** a read-only `VaultFederationServer` serving a vault with two committed revisions and an explicit Ed25519 `PeerAllowlist`
- **WHEN** an allowlisted peer invokes `QueryHead`, `QueryMetadata`, `FetchPinnedSnapshot`, and `EvaluateDatalog` over in-memory, Quinn (`noq`), or Iroh loopback transports
- **THEN** all three transports return deterministic scope-filtered results for both head and pinned earlier revisions without mutating the served vault.

#### Scenario: Explicit Ed25519 allowlist refusal and budget enforcement

- **GIVEN** a `VaultFederationServer` configured with an empty or peer-specific `PeerAllowlist` and explicit `FederationLimits`
- **WHEN** an unallowlisted peer connects over in-memory, Quinn, or Iroh, or an allowlisted peer requests a limit exceeding the server ceiling or exceeding `max_rows` / `max_bytes` / `max_work`
- **THEN** the unallowlisted peer is refused fail-closed before any vault state is read, and oversized or exceeded requests return `BudgetExceeded` or bounded partial results without mutating any vault.

### Requirement: Remote iroh:// vault attachment in federated queries

The CLI SHALL support attaching remote read-only peer vaults via `--attach <ALIAS>=iroh://<NODE_ID>[@<REVISION>]` alongside local `--attach` paths in `mneme memory query` and `mneme memory prove`, plus `mneme memory serve` for serving a vault strictly read-only to allowlisted Ed25519 peers. Remote attachments SHALL preserve `(alias, root, peer, requestedRevision, servedRevision)` metadata and vault-tagged provenance `supports` without duplicating records into the primary ledger.

#### Scenario: Cross-vault join and pinned revision determinism over iroh:// attach

- **GIVEN** a remote vault served by `mneme memory serve` with two committed revisions and an authorized local primary vault
- **WHEN** `mneme memory query` or `mneme memory prove` runs with `--attach bookmarks=iroh://<NODE_ID>@<REV1>`
- **THEN** only `<REV1>` facts participate in the cross-vault join, no records are written to either vault, result metadata records `(alias, root, peer, servedRevision)`, and Datalog `supports` preserve originating vault provenance.
