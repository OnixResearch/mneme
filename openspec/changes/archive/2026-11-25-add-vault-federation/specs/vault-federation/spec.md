# vault-federation Specification

## Purpose

Provide strictly read-only multi-vault attachment (`--attach <ALIAS>=<VAULT_ROOT>[@<REVISION>]`) for cross-vault Datalog queries and bounded Prolog search while preserving pinned revisions, scope isolation, complete-predicate negation, and vault provenance.

## ADDED Requirements

### Requirement: Read-only multi-vault Datalog federation

The adapter SHALL support attaching read-only external vaults (`alias`, `root`, optional `revision`) to a Datalog query without modifying attached vaults or contending with concurrent writers. Every participating vault SHALL be pinned to an explicit revision (defaulting to head at query start), evaluated under unified work, row, and time bounds, and reported with `(alias, root, servedRevision)` metadata and originating vault `supports`.

#### Scenario: Cross-vault join without duplicating records

- **GIVEN** a primary vault holding `principle` entities and an attached vault holding `paper` entities with matching labels
- **WHEN** a federated query joins across both vaults using `vault_entity` or unified `entity`
- **THEN** matching rows are returned without copying records, result metadata lists `(alias, root, servedRevision)` for every participating vault, and `supports` identify each originating vault.

#### Scenario: Pinned revision determinism and locked-vault refusal

- **GIVEN** an attached vault with two committed revisions or an exclusive lock or unreadable ledger
- **WHEN** a federated query pins the earlier revision, or queries an exclusively locked or unreadable attached vault
- **THEN** the pinned query deterministically returns only the earlier revision's facts while reporting the pinned `servedRevision`, and the locked or unreadable vault fails closed without writes.

#### Scenario: Stratified negation and completeness across vaults

- **GIVEN** a federated rule using stratified negation over a declared complete extent across primary and attached vaults
- **WHEN** an attached vault contains a matching or absent fact under complete coverage
- **THEN** negation succeeds or fails truthfully per vault and complete-predicate checks enforce completeness across all participating vaults.

### Requirement: Federated read-only Prolog input images

The Prolog adapter SHALL support assembling an immutable federated input image across the primary workspace and strictly read-only attached vaults, pinning every vault to an explicit revision and eligibility generation, exposing unified and vault-tagged base relations, and reporting `(alias, root, served-revision)` metadata for every participating vault.

#### Scenario: Join across primary and attached vaults

- **GIVEN** a primary vault and an attached read-only vault with distinct entities in the authorized scope
- **WHEN** a bounded Prolog query runs with `--attach` naming both vaults
- **THEN** the query joins facts across both vaults under the configured search bounds and reports `(alias, root, served-revision)` for every participating vault.

#### Scenario: Reject unreadable or barrier-crossed attached vault

- **GIVEN** an attached vault that is unreadable, exclusively locked, or advances its eligibility generation during search
- **WHEN** the federated Prolog query validates the vaults
- **THEN** the request fails closed without admitting partial bindings or mutating any attached vault.
