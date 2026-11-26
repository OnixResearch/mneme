# Tasks

## Phase 1 — `mneme_kernel::calm` & `mneme_kernel::hlc` (+ Lean 4 Proofs)
- [x] Implement `mneme_kernel::calm` (Stratum M vs Stratum B classification, inflationary suppression join, `CalmSeal` gate) and `mneme_kernel::hlc` (`HybridTimestamp`, `tick_local`, `receive`, `ClockSkewExceeded` guard).
- [x] Prove inflationary/ACI Stratum M properties and HLC causal monotonicity in `mneme-core/proofs/kernel/` (`verify-kernel-proofs.mjs --update`, `just proofs`).

## Phase 2 — Barrier-First Incremental Sync & HLC Persistence
- [x] Unconditionally merge `PortableRetentionState` *before* applying records in `portability/ingest.rs:119-128, 173-237` (`ingest_into` and `ingest_delta`).
- [x] Persist `hlc_physical_ns` / `hlc_logical` on `revisions` (`coordinator/mod.rs:824-837`), attach `hlc` to `mneme-sync` and `irpc` envelopes, and gate federated `absence_established` on `CalmSeal`.
- [x] Thread `read_hlc` through `FetchPinnedSnapshotRequest`, `EvaluateDatalogRequest`, and multi-vault `--attach` resolution in `mneme-api/src/federation/` & `mneme-cli`.

## Phase 3 — Verification
- [x] Add multi-peer concurrent forget+append incremental sync tests, unsealed federated negation refusal tests, and 1,000-trial $\pm 500\text{ ms}$ skew 3-vault causal-cut tests; verify all core & app gates pass.
