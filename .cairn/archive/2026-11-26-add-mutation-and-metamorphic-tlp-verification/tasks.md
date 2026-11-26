# Tasks

## Phase 1 — Dual-Layer Mutation Auditing
- [x] Implement `mneme-core/scripts/audit-kernel-spec-strength.mjs` to run first-order Rust mutants on `crates/mneme-kernel/src/*.rs` through Charon/Aeneas + `lake build`, strengthen any under-specified Lean theorems until 0 non-equivalent mutants survive.
- [x] Add scoped `cargo-mutants` configuration + `just audit-mutants` + scheduled CI lane targeting the ~15 shell↔kernel adapter files with a ≥90% kill-rate ratchet.

## Phase 2 — Metamorphic & TLP Suites (`mneme-eval`)
- [x] Implement the 3 `mneme-recall` MRs (foreign-scope non-interference, commit-order commutation, monotonic exact-term boost & retraction exclusion) in `mneme-eval/src/suites/metamorphic/`.
- [x] Implement the 3 `mneme-datalog` MRs (permutation/α-renaming invariance, TLP predicate partitioning, federation sharding invariance) and 2 `mneme code index` MRs (incremental vs `--full` confluence, trivia invariance).

## Phase 3 — Verification
- [x] Verify all 8 MRs pass across ≥100 randomized seeds in `< 15s`, confirm injected scope/join/tombstone faults are caught, and pass `just check` + `mneme-eval` gates.
