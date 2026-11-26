# iroh-p2p-sync Specification

## Purpose
Serverless peer-to-peer BLAKE3 blob and portable revision-bundle replication over Iroh (`iroh`, `iroh-blobs`), local-first LAN/DHT address lookup (`iroh-mdns-address-lookup`, `iroh-mainline-address-lookup`), and private-topic head-revision gossip (`iroh-gossip`) with deny-by-default Ed25519 NodeId authorization and fail-closed Mneme ledger verification.

## Requirements

### Requirement: Deny-by-default Ed25519 peer allowlist and discovery separation

`mneme-sync` SHALL enforce an explicit, deny-by-default allowlist of Ed25519 `EndpointId` (NodeId) keys and optional allowed scopes at both incoming ALPN accept boundaries and outgoing pull/gossip paths. Address discovery (`iroh-mdns-address-lookup`, `iroh-mainline-address-lookup`, or memory lookup) SHALL resolve network addresses only and MUST NEVER grant peer trust.

#### Scenario: Unknown or non-allowlisted peer is refused

- **GIVEN** a sync node whose allowlist does not contain peer `P` (even if `P`'s address was discovered via mDNS or memory lookup)
- **WHEN** `P` attempts to connect to `iroh-blobs`, `iroh-gossip`, or `/mneme/sync/1`, or the local node is asked to pull from `P`
- **THEN** the connection or pull is refused fail-closed without writing to the local workspace.

### Requirement: Verified BLAKE3 blob and portable bundle replication with fail-closed ingest

Peers SHALL replicate immutable BLAKE3 source blobs and portable revision bundles (`MNEMEBK1`) over `iroh-blobs` using Bao verified streaming, and receiving peers MUST ingest pulled bundles through Mneme's restore/commit/verify pipeline (`portability::restore`, `portability::ingest_into`, and `verify_workspace(VerifyMode::Full)`), failing closed on any digest, parent-chain, or manifest mismatch without using `iroh-docs` as a ledger replacement.

#### Scenario: Two-peer pull restores or updates a workspace and passes verify

- **GIVEN** two mutually allowlisted peers where peer A serves a committed `project:cedar` scope
- **WHEN** peer B runs `mneme sync pull` and subsequently re-pulls the same revision
- **THEN** the first pull restores and verifies the workspace (`mneme workspace verify` reports `healthy: true`), the re-pull is idempotent (`already-up-to-date`) with zero duplicate records, and tampered bundles or conflicting histories fail closed.

### Requirement: Private-topic head-revision gossip triggers verified pulls

Peers MAY subscribe to a private `iroh-gossip` topic keyed by `vault_id` to broadcast lightweight `(vault_id, head_revision_digest, seq)` announcements; receiving peers MUST ignore unauthorized senders or mismatched `vault_id` messages and MUST NEVER mutate SQLite ledger state directly from gossip, instead triggering a verified `iroh-blobs` pull and local ingest.

#### Scenario: Gossip head announcement triggers verified pull

- **WHEN** an allowlisted serving peer broadcasts a `HeadAnnouncement` on the vault's private gossip topic
- **THEN** a listening allowlisted peer pulls the referenced portable bundle over `iroh-blobs`, ingests it through Mneme's restore/commit pipeline, and passes `verify_workspace(VerifyMode::Full)`.

### Requirement: Fault-tolerant replication across NAT, loss, disconnect, and partition

`mneme-sync` SHALL converge without partial ledger corruption or duplicate records across direct LAN (relay disabled), NAT/router traversal, packet loss and latency, mid-transfer link disconnects with idempotent resume, and network partitions followed by heal, as verified by Linux-namespace `patchbay` fault-injection tests.

#### Scenario: Fault-injected peer sync converges with verified identical state

- **GIVEN** two mutually allowlisted peers in isolated Linux network namespaces
- **WHEN** a pull is subjected to NAT traversal, `tc netem` packet loss/latency, mid-transfer `link_down`/`link_up`, or a `100%` packet-drop partition followed by heal
- **THEN** failed or interrupted pulls leave no partial or corrupt workspace state, subsequent pulls converge idempotently, and both peers pass `verify_workspace(VerifyMode::Full)` with matching synced head revision and identical records/blobs.
