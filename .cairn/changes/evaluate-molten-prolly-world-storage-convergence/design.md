# Design: Benchmark-Gated Convergence onto `origin/molten` Prolly World Storage

## 1. Mapping Mneme State to Molten World Primitives

| Mneme Concept | `origin/molten` Primitive | Key Invariant |
| --- | --- | --- |
| Per-scope canonical record map (`merkle_map_nodes`) | `prolly_map` (history-independent semantic-state map) | Exact profile binds key/value codecs, unsigned lexicographic key order, zstd node compression, and BLAKE3 framing |
| Workspace revision manifest & commit | `worldcommit` + typed world root | Single atomic commit per revision with `O(changed * log N)` structural sharing |
| Copy-on-write agent memory branches (`mneme_branch_*`) | `world_branch_authority` + `world_head` + `world_merge` | Explicit typed diff & conflict sets; arrival order never auto-merges |
| Deterministic evaluation & time-travel debugging | `world_snapshot` + `world_replay` capsules | Exact replay of multi-agent memory turns from `(artifact_closure, initial_world_root, effect_log)` |
| Hard forgetting / erasure barriers | Per-scope ciphertext values + key-tree puncture + `retention` clearance | Forgotten plaintext never sits unencrypted in Prolly chunks; erasure advances `eligibility_generation` and drops unpinned chunks |

## 2. Upstream Rising-Tide Performance Work (`brittonr/aspen` `origin/molten`)

Before running the final GO/NO-GO gate, profile and close any edit-path bottlenecks directly in `brittonr/aspen/src/prolly_map`:

1. **Batched structural mutation:** Apply multi-record commits in one sorted bottom-up pass rather than per-key tree rewrites.
2. **Bounded LRU node cache + compressed at-rest nodes:** Mirror Mneme Wave 17–18's proven wins (bounded in-memory node LRU + `zstd` chunk compression) directly inside Molten's `prolly_map` store so every Molten consumer benefits.
3. **O(1) point & history-page reads:** Maintain indexed `(doc_id, rev_seq)` secondary range prefixes so `open_note` and `history_page` never scan full snapshots (`replayed_snapshot_reads == 0`).

## 3. Matched Quiet-Host Evaluation Protocol

- Implement `MoltenWorldStore` behind a compile-time/config-selected trait boundary in `mneme-store` alongside the existing SQLite `MMZ2` backend so both arms run the exact same `first-journey-stages` and `sustained` binaries on the exact same machine.
- Run alternating paired arms on `aspen3` at `load1 < 4.00` across `1k`, `10k`, and `100k` notes (ZFS) and 4k sustained (tmpfs + ZFS).
- Record full receipts (`manifest.json`, `gate.json`, `verdict.json`, SHA-256 digests) in `docs/benchmarks.md` before making the GO/NO-GO cutover decision.
