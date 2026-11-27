# Tasks

## Phase 1 — `mneme_kernel::{argumentation, opinion}` & Lean 4 Proofs
- [x] Implement `mneme_kernel::argumentation` (Dung grounded labelling `IN`/`OUT`/`UNDEC`) and `mneme_kernel::opinion` (fixed-point rational Subjective Logic $\oplus$, $\underline{\diamond}$, $\otimes$).
- [x] Prove uniqueness, conflict-freeness, admissibility, simplex preservation, $\oplus$ AC, $\underline{\diamond}$ idempotence, and $\otimes$ non-inflation in `mneme-core/proofs/kernel/` (`verify-kernel-proofs.mjs --update`, `just proofs`).

## Phase 2 — Wire `Challenges`, Defeat Propagation, & Read-Only Opinions
- [x] Compile ASPIC+ rebuttals, `SupportRelation::Challenges` undercuts, and undermines in `mneme-memory/src/beliefs.rs`, attaching `ArgumentationVerdict` to `Explanation` and `ConflictGroup`, and expose `challenge(Assertion, Source)` in `mneme-datalog/src/engine.rs:893`.
- [x] Wire `RootIdentity`-partitioned Subjective Logic fusion ($\underline{\diamond}$ within root, $\oplus$ across roots) into `Corroboration`, `Explanation`, and `WorkspaceClaimItem` (`globalworkspace/query.rs:330-346`), strictly preserving non-promotion.

## Phase 3 — Verification
- [x] Add reinstatement, echo-chamber invariance, independent-corroboration, `Challenges`-conflict, and vacuous-vs-falsified tests; re-pin `mneme` and verify all core & app gates pass.
