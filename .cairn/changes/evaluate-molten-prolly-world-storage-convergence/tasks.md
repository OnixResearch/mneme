# Tasks

## Upstream Rising-Tide (`brittonr/aspen`, `origin/molten`)
- [ ] Profile `src/prolly_map` + `src/worldcommit` under Mneme's 1k/10k/100k single-edit and bulk-seed workloads.
- [ ] Land upstream batched Prolly updates, bounded LRU node caching, and zstd at-rest chunk compression in `brittonr/aspen` (`origin/molten`) with conformance and determinism tests.

## Engine (`OnixResearch/mneme-core`)
- [ ] Extract a clean backend trait in `crates/mneme-store` isolating canonical map/commit/branch/history operations so SQLite `MMZ2` and `MoltenWorldStore` can be A/B benchmarked identically.
- [ ] Implement `MoltenWorldStore` over `prolly_map`, `worldcommit`, `world_branch_authority`, `world_merge`, and `world_replay` capsules with per-scope ciphertext + key-puncture erasure enforcement.
- [ ] Add full differential parity and fault-injection tests (`world_faults`) verifying identical visibility, conflict, branch, and erasure behavior vs SQLite `MMZ2`.

## Evaluation & Decision (`OnixResearch/mneme`)
- [ ] Pin updated `mneme-core` and `origin/molten` revisions.
- [ ] Execute the quiet-host (`load1 < 4.00`) paired `#169` (`1k/10k/100k`) and `#17` (tmpfs + ZFS) GO/NO-GO benchmark comparing SQLite `MMZ2` vs `MoltenWorldStore` and publish full receipts in `docs/benchmarks.md`.
- [ ] If **GO**: implement lossless SQLite-to-Molten vault migration (`mneme workspace migrate-storage`), switch default backend, and retire `merkle_map_nodes` / custom CoW branch storage. If **NO-GO**: record the verified verdict and keep SQLite `MMZ2` inside `mneme-memory-ext`.
