# Why

After Mneme runs as an `origin/molten` System Extension using Molten's fabric, UCAN authority, ciphertext `world_distribution`, SAM dataspace, and Wasm Component Actors, one major duplicated layer remains: **canonical state storage and branching**.

- Mneme currently maintains a custom SQLite + `MMZ2` zstd `merkle_map_nodes` + custom copy-on-write branches + custom deterministic replay harness inside `mneme-store` (`5,094`-line `coordinator/mod.rs` + `3,387`-line `branch.rs`).
- `origin/molten` already owns **history-independent Prolly semantic-state maps** (`src/prolly_map`), **typed world commits & roots** (`src/worldcommit`), **branch head authority & typed diff/merge** (`src/world_branch_authority`, `src/world_head`, `src/world_merge`), **world execution snapshots** (`src/world_snapshot`), and **exact deterministic replay capsules** (`src/world_replay`, `src/world_faults`).

However, `origin/molten:docs/technical/world-state/history-independent-semantic-maps.md` explicitly warns that Prolly map's primary design property is *canonical history-independent root identity*, **not** cheap single-key edits — whereas Mneme Wave 18 achieved `3.46 ms` `open_note` at 100k notes, `14.6 ms` `save` at 10k notes (`4.26 ms` isolated at 100k), and `1.5 GiB` 100k ledger footprint.

Therefore, storage convergence MUST be **strictly benchmark-gated**: evaluate and optimize `origin/molten`'s `prolly_map` + `worldcommit` upstream (Rising-Tide) until it meets or beats Mneme's `#169` 1k/10k/100k flat-curve gate and `#17` sustained workload, and only retire Mneme's SQLite `merkle_map_nodes` layer if the pre-registered GO gate passes cleanly.

# What Changes

- **Upstream `prolly_map` incremental edit & cache profiling (`brittonr/aspen` `origin/molten`):** Benchmark `origin/molten`'s `prolly_map` + `worldcommit` under Mneme's exact 1k/10k/100k note workloads and 4k sustained workload; land any needed upstream structural optimizations (batched path-copy updates, zstd node compression, bounded LRU page/node cache, O(1) scoped lookups) in `brittonr/aspen` rather than working around them in Mneme.
- **Shadow storage adapter & differential parity (`mneme-core`):** Implement a `MoltenWorldStore` backend behind `mneme-store`'s storage trait mapping Mneme scopes, records, branches, and history trees onto Molten's `prolly_map` + `worldcommit` + `world_branch_authority` + `world_replay` capsules (preserving ciphertext-at-rest and `mneme-kernel` Lean-verified visibility/erasure proofs).
- **Pre-registered `#169` + `#17` A/B kill gate (`mneme`):** Run matched quiet-host (`load1 < 4.00`) 3-tier (`1k/10k/100k`) `#169` and 66-phase `#17` comparisons between Wave 18 SQLite `MMZ2` and `MoltenWorldStore`, plus deterministic fault-injection replay via Molten's `world_faults` / `world_replay` capsules.
- **Conditional cutover or explicit NO-GO retention:** On **GO**, migrate `mneme-store` default storage to `MoltenWorldStore` (with lossless migration from existing SQLite ledgers) and retire custom `merkle_map_nodes` + custom CoW branch storage; on **NO-GO**, record the exact measured delta and retain SQLite `MMZ2` as the System Extension's internal store.

# Kill Gate & Non-Claims

- **Pre-registered GO/NO-GO adoption gate (all required for GO):**
  - `#169` three-tier (`1k/10k/100k`) quiet-host gate: **`17/17` PASS** (`open_note`, `refresh`, `startup_recovery`, `history_page`, `save` all `p50_ratio <= 2×` from 1k to 100k; `save p95 <= 50 ms` at 10k and 100k; 100k storage footprint `<= 1.5 GiB`).
  - `#17` 4k sustained workload (tmpfs & ZFS): no regression `> 10%` on warm single-record commit p50 or p95 vs Wave 18 SQLite `MMZ2`.
  - **Correctness & erasure:** `100%` differential parity across all `mneme-store`, `mneme-memory`, `mneme-retention`, and `mneme-eval` suites, including cryptographic key-puncture erasure and exact `world_replay` determinism.
  - **Lossless migration:** Automated upgrade/verify tool migrates existing SQLite vaults to `MoltenWorldStore` with bit-for-bit revision and digest equivalence.
- **Non-claims:** Storage convergence is strictly contingent on passing the quiet-host `#169`/`#17` gate; if `prolly_map` cannot match Wave 18 performance without unacceptable complexity, Mneme honestly records `NO-GO` and retains SQLite `MMZ2` inside `mneme-memory-ext`.
