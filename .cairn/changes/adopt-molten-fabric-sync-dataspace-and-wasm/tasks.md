# Tasks

## Upstream Rising-Tide (`brittonr/aspen`, `origin/molten`)
- [ ] Under narrow Kiln claims in `brittonr/aspen` (`origin/molten`), wire a cryptographic-erasure barrier verification hook into `content_replication` (`protected_form`) and `retention` remote clearance so erased ciphertext digests are refused on sync and unpinned cluster-wide.
- [ ] Verify `wasm_component` closed effect profiles support Mneme's `mneme:plugin/vault-extension@0.1.0` WIT world with zero ambient WASI imports and deterministic epoch bounds.

## Engine (`OnixResearch/mneme-core`)
- [ ] Implement ciphertext-only `WorldReplicationBridge` binding Mneme GGM key-tree puncturing and `eligibility_generation` lineage proofs to Molten `dag_sync`, `content_replication`, and `retention` clearance.
- [ ] Publish workspace heads, Inbox proposals, DBSP Regime Drift alerts, and conflict sets as Synit/SAM dataspace assertions/retractions gated by caller UCAN scopes.
- [ ] Retire standalone `crates/mneme-sync` once Molten fabric replication passes all sync, conflict-set, chunked-media, and stale-peer resurrection tests.

## App (`OnixResearch/mneme`)
- [ ] Pin updated `mneme-core` and `origin/molten` revisions.
- [ ] Switch `mneme-desktop` and `mneme-android` to automatic background Molten sync (notes, records, decisions, comments, and chunked media) and SAM `Observe` reactive updates, removing the 6-second polling loop and manual `mneme exchange` split.
- [ ] Migrate `mneme-desktop` vault plugins from `wasmi` to Molten's `wasm_component` actor host, remove `wasmi`/`wat` workspace dependencies, and port all plugin-host acceptance tests.
- [ ] Run end-to-end Desktop <-> Android <-> fleet-agent ciphertext sync + erasure-resurrection + live `Observe` acceptance suites and pass `just check` + `just rust-test`.
