# Why

Knowledge in practice lives across separate write-isolated Mneme vaults (such as external literature, mined repository invariants, and experimental logs). Executing a cross-vault relational join or goal search previously required duplicating records from one vault into another, inflating ledgers and separating records from their authoritative source revisions.

# What Changes

- Add strictly read-only multi-vault attachment (`--attach <ALIAS>=<VAULT_ROOT>[@<REVISION>]`, repeatable) to `mneme memory query` and `mneme memory prove`.
- Add read-only workspace opening (`Workspace::open_read_only`) in `mneme-store` with zero writes and zero lock contention with concurrent WAL writers, failing closed on unreadable or exclusively locked vaults.
- Expose federated unified base predicates (`entity/3`, `relation/3`, `assertion/4`, `denial/4`, `hypothesis/4`) and vault-tagged base predicates (`vault_entity/4`, `vault_relation/4`, `vault_assertion/5`, `vault_denial/5`, `vault_hypothesis/5`, `vault_evidence/3`, `vault_document/4`, `vault_derivation/3`, `vault_source/4`, `vault_record/2`) under the existing unified work, row, and time bounds.
- Pin every participating vault to an explicit revision (defaulting to its head at query start), report `(alias, root, requestedRevision, servedRevision)` metadata for every vault, and preserve originating vault provenance in Datalog `supports`.

# Capabilities

## New Capabilities

- `vault-federation`: Read-only multi-vault federation across write-isolated workspaces for Datalog and Prolog queries.

## Modified Capabilities

None.

# Impact

Updates `mneme-store`, `mneme-datalog`, `mneme-prolog`, `mneme-api` in `OnixResearch/mneme-core`, and `mneme-cli` in `OnixResearch/mneme`. Single-vault defaults, publication boundaries, and record schemas remain unchanged; federated Datalog builds cannot be published into a single workspace's projection registry.

# Dependencies

- [Datalog views](../2026-11-10-add-datalog-views/proposal.md) (`add-datalog-views`): bounded relational projection, completeness barriers, and derivation provenance.
- [Prolog reasoning](../2026-11-11-add-prolog-reasoning/proposal.md) (`add-prolog-reasoning`): immutable scoped input image and bounded engine isolation.
- [Bounded query modes](../2026-11-14-add-bounded-query-modes/proposal.md) (`add-bounded-query-modes`): declared query modes and identity-bound readback.
- [Shared architecture](../../../../docs/architecture.md): authority and cross-engine isolation boundaries.
