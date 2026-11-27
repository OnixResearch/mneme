# Design: Merkle History Trees, Proof-Carrying Receipts, & Lakatosian Research Programmes

## 1. Crosby–Wallach Merkle History Tree (`mneme_kernel::history_tree` + `mneme-store` + `mneme-sync`)
- Persist `history_tree_nodes(level INTEGER, idx INTEGER, digest BLOB, PRIMARY KEY (level, idx))` in SQLite updated atomically in `coordinator/commit.rs:533-548` in $O(\log N)$ per commit (`BLAKE3(0x00 || seq_le || revision_id || manifest_digest || eligibility_generation_le)` leaves; `BLAKE3(0x01 || left || right)` interior nodes).
- Implement pure `no_std`, Lean-proved `verify_consistency_proof` and `verify_inclusion_proof` in `mneme_kernel::history_tree`.
- Attach `SignedTreeHead` + `ConsistencyProof(old_size, new_size)` to `SyncControlRequest` and `InclusionProof(seq, tree_size)` to `PinnedSnapshotPayload`; on consistency mismatch, emit and gossip a compact self-verifying `EquivocationProof(sth_1, sth_2)`.

## 2. Proof-Carrying Receipts (`verify-kernel-proofs.mjs` ↔ `codecmd/oracle.rs`)
- Emit `mneme-kernel-proof-receipt/v2` containing `verdict: "passed"`, BLAKE3 Merkle root over `crates/mneme-kernel/src/*.rs` + `MnemeKernel.lean` + `inventory.json`, compressed `lean4export` proof artifact checked by an independent minimal checker (`lean4checker`), and an Ed25519 signature over canonical Preserves bytes.
- Update `mneme/crates/mneme-cli/src/codecmd/oracle.rs:95-102, 356-389` to verify the signature and source-tree BLAKE3 binding against the indexed Git rev before admitting `verdict = verified` (downgrading unsigned/unmatched JSON to `unverified-claim`). Reuse the envelope for signed retention erasure receipts.

## 3. Typed `ReproducibilityReceipt` & Lakatosian Programme Bundle (`mneme.research-programme`)
- Promote `OracleVerdict` / `ReproducibilityReceipt` to a typed Preserves record projected into Datalog as `verdict(V, Target, Outcome, ArtifactDigest, ToolchainDigest, EvalRev)` binding `(subject_digest, git_rev, flake_lock_digest, command_spec_digest, seed_class, boundary_conditions, outcome, metrics_digest)`.
- Ship `examples/research-programme-rules.json` linking `hard_core_invariant`, `protective_belt_hypothesis`, and `ReproducibilityReceipt` episodes to derive:
  - `stale_verdict(V, Target)` whenever `subject_digest` or `flake_lock_digest` drifts from head;
  - `problemshift_status(Prog, Rev1, Rev2, Class)` (`Progressive` vs `Degenerating` when waivers/skips rise or `boundary_conditions` shrink vs `HardCoreBreach`).

## Verification Plan
- 100k-revision benchmark: `ConsistencyProof` + verification $< 1\text{ ms}$ / $< 1.5\text{ KiB}$; Byzantine seq-12 rewrite triggers immediate `EquivocationDetected` on first `GetVaultHead`.
- E2E receipt test: `node mneme-core/scripts/verify-kernel-proofs.mjs | mneme code ingest-oracle ... --kind just-proofs` succeeds; 1-byte tamper fails standalone minimal checker in `< 2s`; forged `{"ok": true}` is rejected/downgraded.
- Lakatosian test: editing a verified file moves its verdict to `stale_verdict`; adding a skip/waiver classifies `Rev1 -> Rev2` as `Degenerating`, while adding a passing falsifiable case with $\le$ waivers classifies as `Progressive`.
