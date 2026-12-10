# Design: Native `origin/molten` Sync, SAM Dataspace, and Wasm Component Plugins

## 1. Ciphertext-Only `world_distribution` + Key-Puncture Cryptographic Erasure

Molten's `world_distribution` and `dag_sync` distribute immutable content-addressed closures and leave deletion to Molten's `retention` workflow (`origin/molten:docs/world-distribution.md`). To preserve Mneme's hard-forgetting invariant without fighting content addressing:

1. **Per-scope & per-source envelope encryption:** Before any record bundle or media chunk crosses `WorldReplicationBridge`, `mneme-memory-ext` encrypts payloads under the scope's hierarchical key tree (GGM key-puncture tree already implemented in `mneme-store`/`mneme-core`), tagging each object with Molten `protected_form = EncryptedScopeEnvelope`.
2. **Signed barrier-checked DAG traversal:** Each peer exchanges detached head claims carrying `(scope, eligibility_generation, head_digest, history_tree_root, ancestry_proof)`. Molten's `dag_sync` transfer/verification ports reject any closure whose head does not descend from the local scope barrier.
3. **Two-stage forgetting across peers:**
   - **Immediate cryptographic erasure:** Puncturing the record/source key in the scope's key tree and advancing `eligibility_generation` makes every replicated ciphertext blob permanently undecryptable even before network clearance finishes.
   - **Physical clearance:** Emit a Molten `retention` tombstone + remote-clearance plan unpinning the forgotten ciphertext digests across `content_replication` peers and `content_store_adapter` object stores.
4. **Upstream Molten seam (`brittonr/aspen`):** Expose a first-class cryptographic-erasure barrier hook in Molten's `content_replication` / `retention` clearance coordinator so `protected_form` verification and unpinning compose cleanly without Mneme-specific hacks.

## 2. Synit/SAM Dataspace Reactive Subscriptions

Map Mneme state transitions into canonical Preserves dataspace assertions inside `mneme-memory-ext`:

- `<mneme-head-v1 scope rev_id seq eligibility_gen>` — updated atomically on commit.
- `<mneme-proposal-v1 scope record_id kind actor>` — asserted on `Proposed` record commit; retracted immediately on `Accept`, `Dismiss`, or `Forget`.
- `<mneme-regime-drift-v1 scope assertion_id violated_clause>` — maintained incrementally by DBSP IVM.
- `<mneme-sync-conflict-v1 scope doc_id competing_heads>` — asserted when Molten detached head claims form a non-singleton conflict set.

`mneme-desktop`, `mneme-android`, and MCP clients register `Observe` patterns over their UCAN-authorized scopes instead of polling every 6 seconds or calling `mneme_watch_poll`. Disconnect or capability revocation automatically retracts session assertions per Synit/SAM turn semantics.

## 3. Vault Plugins on Molten Wasm Component Actors

Replace `crates/mneme-desktop`'s `wasmi` interpreter host with `origin/molten`'s `wasm_component` runtime:

- Define a tight WIT world `mneme:plugin/vault-extension@0.1.0` importing strictly bounded, capability-gated functions (`read-note`, `propose-edit`, `emit-view-rows`, `emit-import-preview`) — **zero ambient WASI**, zero network, zero filesystem, zero direct commit authority.
- Load plugins through Molten's `VerifiedBundle::load` + `Actor::install` with per-vault user capability grants bound to the exact component BLAKE3 digest (changed code requires re-grant, matching Mneme's existing plugin contract).
- Run plugin turns via `wasm_component::Engine` epoch-interrupted bounded execution; all returned edits land in the Inbox as `Proposed` records.
