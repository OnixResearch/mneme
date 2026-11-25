# Multi-vault federation design

## Authority and read-only isolation

Each vault remains the sole authority for its own committed history and eligibility barrier. Attached vaults are opened through `Workspace::open_read_only`, which uses SQLite `SQLITE_OPEN_READ_ONLY` with `PRAGMA query_only = ON` (and `immutable=1` only when neither a live `-wal` nor `-shm` exists, avoiding directory writes on read-only mounts), never creates or modifies `workspace.lock`, and never runs in-place schema or membership migrations. Because SQLite WAL readers run concurrently with writers without acquiring write locks, attached vaults experience zero lock contention with normal commits. If a vault's ledger is unreadable, unmigrated, or held under an exclusive sweep or SQLite exclusive lock, opening fails closed before evaluation begins.

## Federation surface and provenance

For `mneme-datalog`, `Service::build_federated` pins the primary workspace (`alias = "primary"`) and each attached vault to an explicit revision (defaulting to each vault's head at query start) and checks every vault's eligibility generation before and after evaluation. Unified base predicates (`entity/3`, `relation/3`, `assertion/4`, `denial/4`, `hypothesis/4`, `evidence/2`, `document/3`, `derivation/2`, `source/3`) are loaded from all participating vaults, while canonical `vault_*` extents (`vault_entity/4`, `vault_relation/4`, `vault_assertion/5`, `vault_denial/5`, `vault_hypothesis/5`, `vault_evidence/3`, `vault_document/4`, `vault_derivation/3`, `vault_source/4`, `vault_record/2`) are materialized when declared in `base-predicates`. Every canonical premise records its originating vault alias (`vault` and `vaults`), and `same_proof` distinguishes derivations across different originating vaults so duplicate record identities never collapse provenance. Federated builds cannot be published to a single workspace's projection registry.

For `mneme-prolog`, `snapshot::build_federated_input_image` assembles an immutable `FederatedImage` carrying `vaults` metadata and `VaultFact` entries across all participating vaults, sealed into `image_digest` and `input_order_digest`. The worker renders `assertion/3`, `vault_entity/4`, `vault_relation/4`, `vault_assertion/4`, `vault_assertion/5`, `vault_denial/5`, and `vault_hypothesis/5`, plus unified projection rules when `entity/3`, `relation/3`, `assertion/4`, `denial/4`, or `hypothesis/4` are referenced.

## Alternatives considered

1. **Copying records into a scratch workspace**: rejected because it duplicates bytes, breaks write isolation, and adds copy latency.
2. **Dynamic alias-prefixed predicate names (`<alias>_entity`)**: rejected in favor of static `vault_*` canonical extents so rule bundle schemas, arity checks, and `complete_predicates` remain statically validated without per-vault schema mutation.
