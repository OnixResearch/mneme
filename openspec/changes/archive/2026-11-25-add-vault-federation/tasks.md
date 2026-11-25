# Tasks

## 1. Read-only store opening

- [x] 1.1 Add `Workspace::open_read_only` in `mneme-store` with SQLite read-only/query-only flags, non-mutating layout checks, and exclusive-lock/unreadable refusal; verify with unit/integration tests covering concurrent shared commit locks, exclusive sweep locks, `0555` directories, and `0000` ledgers.

## 2. Federated Datalog engine and provenance

- [x] 2.1 Add `VaultAttachment`, `VaultRevision`, `FederatedBuildRequest`, `Service::build_federated`, `vault_*` canonical schemas, and vault-tagged `Premise`/`Derivation` provenance in `mneme-datalog`; verify cross-vault joins, pinned-revision determinism, stratified negation with `complete_predicates`, scope isolation, and locked-vault refusal.

## 3. Federated Prolog image and API dispatch

- [x] 3.1 Add `FederatedImage`, `build_federated_input_image`, and `run_federated_query` in `mneme-prolog`, plus `ApiService::execute_federated_reason` in `mneme-api`; verify cross-vault Prolog joins with the real Scryer engine and served-revision metadata.

## 4. CLI `--attach` support and end-to-end verification

- [x] 4.1 Wire `--attach <ALIAS>=<VAULT_ROOT>[@<REVISION>]` (and `--at` on `prove`) into `mneme memory query` and `mneme memory prove`, reporting `(alias, root, servedRevision)` metadata and originating vault provenance in `supports`; verify with CLI integration tests and repo gates.
