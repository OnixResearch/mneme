# Design: Lift Epistemic Semiring, Unified Fact Admission, & Convergent Capabilities into `mneme-kernel` + Lean 4

## Kernel Modules & Lean 4 Theorems (`mneme-core/crates/mneme-kernel/` + `proofs/kernel/`)

1. **`mneme_kernel::epistemic`**
   - Pure enum `EpistemicStatus { Rejected, Proposed, Accepted }` with `join` (`min`) and `union` (`max`), `is_active` (`!= Rejected`), and `negation_blocks` (`!= Rejected` or 3-valued gate).
   - **Lean 4 theorems:** Commutative idempotent semiring axioms (associativity, commutativity, identity `ONE = Accepted`, annihilator `ZERO = Rejected`, distributivity), monotonic non-promotion (`join a b ≤ a ∧ join a b ≤ b`), and annihilator exclusion (`is_active Rejected = false`).
2. **`mneme_kernel::admission`**
   - Pure struct `AssertionAdmissionInput { has_accepted_decision, has_current_basis, suppressed, subject_live }` → `assertion_admissible(input) -> bool`.
   - Pure function `non_monotonic_rule_admissible(coverage: CoverageStatus) -> bool`.
   - **Lean 4 theorems:** Suppressed, unbacked, unaccepted, or dangling-subject assertions are never admitted; incomplete coverage never admits negation or aggregates.
   - Wired into `mneme-datalog/src/engine.rs`, `mneme-datalog/src/ivm.rs`, and `mneme-prolog/src/snapshot.rs` so all three engines share one formally verified admission gate.
3. **`mneme_kernel::capability`**
   - Pure delegation link check `attenuation_valid(parent, child, depth, max_depth)` enforcing `child.authority <= parent.authority`, `scope_subset(child.scope, parent.scope)`, `child.expires_at <= parent.expires_at`, `child.vault_id == parent.vault_id`, and `depth <= max_depth`.
   - Pure revocation merge/check `is_revoked(chain_ids, revocations)` and G-Set union `merge_revocations`.
   - **Lean 4 theorems:** Transitive non-escalation across arbitrary valid chains (a leaf can never exceed the root's authority, scope, or expiry); G-Set revocation commutativity, associativity, idempotence, and monotonicity (once revoked, never un-revoked under any merge order).
   - Add `mneme-kernel` dependency to `mneme-sync` and delegate pure policy checks from `mneme-sync/src/capability/mod.rs` and `mneme-api/src/federation/`.

## Kernel Rule Compliance
- Per `mneme/AGENTS.md` and `mneme-core/README.md`, every change in `crates/mneme-kernel` MUST run `node scripts/verify-kernel-proofs.mjs --update` and `just proofs` with zero `sorry`s, and re-pin `OnixResearch/mneme` across all 5 pin files.

## Verification Plan
- `just proofs` and `node scripts/verify-kernel-proofs.mjs` pass in `mneme-core` with zero `sorry`s.
- Cross-engine parity test confirms `mneme-datalog`, `ivm`, and `mneme-prolog` admit the exact same assertion set.
- `mneme-sync` and `mneme-api/federation` tests verify delegation attenuation & revocation dominance via `mneme-kernel::capability`.
