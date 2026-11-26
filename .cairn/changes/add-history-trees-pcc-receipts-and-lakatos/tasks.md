# Tasks

## Phase 1 — Crosby–Wallach History Trees (`mneme-kernel`, `mneme-store`, `mneme-sync`, `mneme-api`)
- [ ] Add Lean-proved `mneme_kernel::history_tree` (`verify_consistency_proof`, `verify_inclusion_proof`) and SQLite `history_tree_nodes` $O(\log N)$ maintenance in `coordinator/commit.rs`.
- [ ] Wire `SignedTreeHead`, `ConsistencyProof`, `InclusionProof`, and gossiped `EquivocationProof` into `mneme-sync` and `mneme-api/src/federation`.

## Phase 2 — Proof-Carrying Receipts (`verify-kernel-proofs.mjs` ↔ `oracle.rs`)
- [ ] Upgrade `mneme-core/scripts/verify-kernel-proofs.mjs:255-268` to emit signed `mneme-kernel-proof-receipt/v2` with `verdict: "passed"`, source BLAKE3 Merkle root, and standalone minimal-TCB `lean4export`/`lean4checker` validation.
- [ ] Update `mneme/crates/mneme-cli/src/codecmd/oracle.rs:356-389` to verify signatures + source-tree BLAKE3 binding and reject/downgrade unsigned forged JSON.

## Phase 3 — Typed `ReproducibilityReceipt` & Lakatosian Programme Bundle
- [ ] Add typed `ReproducibilityReceipt` / `OracleVerdict` schema + Datalog projection (`verdict/6`) and checked-in `examples/research-programme-rules.json` deriving `stale_verdict` and `problemshift_status`.
- [ ] Add 100k-rev consistency/equivocation, E2E receipt tamper, and Lakatosian `Progressive`/`Degenerating`/`HardCoreBreach` tests; verify all core & app gates pass.
