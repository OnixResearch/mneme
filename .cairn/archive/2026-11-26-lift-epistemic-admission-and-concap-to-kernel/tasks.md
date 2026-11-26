# Tasks

## Phase 1 — Pure Kernel Modules (`mneme-core/crates/mneme-kernel`)
- [x] Add `mneme_kernel::epistemic` (semiring operations, non-promotion, `ZERO`-annihilator exclusion) and wire `mneme-datalog/src/provenance.rs` to it.
- [x] Add `mneme_kernel::admission` (`assertion_admissible`, `non_monotonic_rule_admissible`) and wire `mneme-datalog` (`engine.rs`, `ivm.rs`) and `mneme-prolog` (`snapshot.rs`) to it.
- [x] Add `mneme_kernel::capability` (monotonic attenuation, vault/scope/authority/expiry/depth checks, tombstone G-Set CRDT merge/dominance), add `mneme-kernel` dependency to `mneme-sync`, and wire `mneme-sync/src/capability/mod.rs` and `mneme-api/src/federation/` to it.

## Phase 2 — Lean 4 Proofs & Proof Ledger (`mneme-core/proofs/kernel/`)
- [x] Author Lean 4 proofs for `epistemic`, `admission`, and `capability` with zero `sorry`s.
- [x] Run `node scripts/verify-kernel-proofs.mjs --update` and `just proofs`, verifying clean build & zero drift.

## Phase 3 — Verification & App Re-Pin
- [x] Add cross-engine parity tests (`mneme-datalog` == `ivm` == `mneme-prolog`) and capability attenuation/revocation tests; pass `just rust-check`, `just octet`, and `octet-all`.
- [x] Re-pin `OnixResearch/mneme` across all 5 pin files and verify `just check` + `verify-core-dependency.mjs checks` pass.
