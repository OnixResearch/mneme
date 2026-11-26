# Tasks

## 1. Read-only irpc federation protocol and transports in mneme-core

- [x] 1.1 Define `VaultFederationProtocol`, `FederationLimits`, `PeerAllowlist`, `VaultFederationServer`, `VaultFederationClient`, and Ed25519 mTLS Quinn (`noq`) + Iroh + in-memory transports in `mneme-api::federation`, plus `ExternalVaultView` / `build_federated_sources` in `mneme-datalog` and `execute_federated_reason_with_sources` in `mneme-api`.
- [x] 1.2 Verify in-memory, Quinn, and Iroh loopback transports, Ed25519 allowlist refusal, scope isolation, pinned-revision determinism, and budget enforcement in `mneme-api/tests/federation.rs`.

## 2. CLI remote attach, serve, and end-to-end verification in mneme

- [x] 2.1 Wire `iroh://<node-id>[@<rev>]` `--attach` resolution and `mneme memory serve` into `mneme-cli` (`memory query`, `memory prove`, `memory serve`), preserving `(alias, root, peer, servedRevision)` metadata and vault provenance `supports`.
- [x] 2.2 Add deterministic offline CLI loopback integration tests for `mneme memory serve` + `mneme memory query` / `mneme memory prove` covering remote cross-vault join, pinned revision determinism, allowlist refusal, and budget bounds, and sync all five `mneme-core` pin files.
