# Remote irpc federation design

## Threat model and transport isolation

`VaultFederationProtocol` is strictly read-only by construction: its four request types (`QueryHead`, `QueryMetadata`, `FetchPinnedSnapshot`, `EvaluateDatalog`) never expose commit, accept, forget, or projection-publication paths, and the server opens the served vault exclusively via `Workspace::open_read_only`.

Peer identity is enforced before vault reads across all three transports:
- **Iroh**: `IrohFederationHandler::accept` reads the authenticated Ed25519 `connection.remote_id()` from the Iroh QUIC handshake and closes non-allowlisted connections immediately.
- **Quinn (`noq`)**: `make_authenticated_server_endpoint` / `make_authenticated_client_endpoint` require TLS 1.3 mutual authentication with self-signed Ed25519 X.509 certificates whose `tbsCertificate.subjectPublicKeyInfo` is verified against `PeerAllowlist` and pinned server `EndpointId`.
- **In-memory**: `VaultFederationServer::local_client_for` gates every dispatched request on `PeerAllowlist::allows(&caller)`.

Every `FetchPinnedSnapshot` and `EvaluateDatalog` request validates positive `FederationLimits` against the server's ceiling (`check_within`), pins `eligibility_generation` before reading, filters records strictly through `mneme_kernel::isolation::record_visible`, bounds snapshot row count and serialized byte size, bounds evaluation wall-clock time via `tokio::time::timeout`, and re-checks `eligibility_generation` before returning.

## Client validation and federated provenance

On `mneme memory query` and `mneme memory prove`, `iroh://<node-id>[@<rev>]` `--attach` specifications fetch `PinnedSnapshotPayload`, validate every decoded `RecordEnvelope` against `SchemaRegistry::production()`, re-verify scope visibility, verify that `served_revision` matches any pinned `@<rev>`, and construct an in-memory `mneme_memory::View` wrapped in `mneme_datalog::ExternalVaultView` with `root = "iroh://<node-id>"` and `peer() = Some("<node-id>")`. No remote records are written to the local SQLite ledger.

## Alternatives considered

1. **Proxying individual Datalog predicates per RPC round-trip**: rejected because cross-vault stratified negation, completeness checks, and unified Prolog image digests require a single consistent pinned snapshot per participating vault.
2. **Allowing unauthenticated `noq` endpoints on localhost**: rejected so Quinn and Iroh enforce the exact same Ed25519 `PeerAllowlist` contract.
