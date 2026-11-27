# Tasks

## Phase 1 — `mneme_kernel::contraction` & Lean 4 Proofs
- [x] Implement well-founded groundedness reachability and Hansson finite-base kernel contraction + entrenchment incision in `mneme-core/crates/mneme-kernel/src/contraction.rs`.
- [x] Prove Inclusion, Success, Core-Retainment, Uniformity, and cycle-free groundedness in `mneme-core/proofs/kernel/` (zero `sorry`s; update ledger via `verify-kernel-proofs.mjs --update`).

## Phase 2 — Well-Founded Withdrawal & `KernelContract` / `revise --plan`
- [x] Replace least-fixpoint `compute_withdrawal` (`mneme-retention/src/lib.rs:2403-2541`) with well-founded groundedness reachability over `RootIdentity` leaves, fixing cyclic-withdrawal survivors and shared-root counting.
- [x] Fix `dependent_derivations` (`lib.rs:2543-2574`) so downstream derivations with surviving independent proofs are not over-broadly invalidated.
- [x] Add `OperationKind::KernelContract` (`plan_kernel_contraction`) in `mneme-retention` and `mneme memory revise --plan` in `mneme-cli` (strictly reviewable `Plan`, zero silent mutation).

## Phase 3 — Verification
- [x] Add regression & `proptest` suites covering cyclic withdrawal ($A \leftrightarrow B$), independent-proof survival, entrenchment incision ordering, and Levi-identity revision plans; verify `just proofs`, `just rust-check`, `octet-all`, and `just check` pass.
