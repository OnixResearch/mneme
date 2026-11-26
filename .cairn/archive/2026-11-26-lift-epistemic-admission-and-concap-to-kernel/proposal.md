# Why

`mneme-core/crates/mneme-kernel` currently proves 47 pure decision functions across 13 modules (128 Lean 4 theorems in `proofs/kernel/`), frozen at pre-swarm scope. Across the 48 newly merged PRs, three security- and soundness-critical decision cores were implemented imperatively outside `mneme-kernel`:

1. **`EpistemicStatus` provenance semiring (`mneme-datalog/src/provenance.rs:17-84`):** Non-promotion (`join(a, b) <= min(a, b)`) and `Rejected = ZERO` annihilator exclusion were enforced ad hoc, leading directly to audit findings `L1` and `L3`.
2. **Fact / assertion admission gate (duplicated & divergent between `mneme-datalog/src/engine.rs:819-837` and `mneme-prolog/src/snapshot.rs:874-880, 1000-1005`):** Having two separate imperative admission gates led directly to audit finding `L4` (Prolog admitting unbacked/suppressed assertions).
3. **Convergent capability attenuation & CRDT revocation (`mneme-sync/src/capability/mod.rs`):** `mneme-sync` is currently the **only** crate in `mneme-core` that does not depend on `mneme-kernel`, despite owning offline delegation attenuation, scope/authority/expiry monotonicity, and CRDT tombstone dominance (`S3`).

# What Changes

- Extract three `no_std`, pure decision modules into `mneme-core/crates/mneme-kernel`:
  1. `mneme_kernel::epistemic` — epistemic semiring lattice (`Rejected < Proposed < Accepted`), `join`/`union` operations, non-promotion, and `ZERO`-annihilator exclusion predicates.
  2. `mneme_kernel::admission` — canonical `assertion_admissible` & `coverage_allows_non_monotonic` predicates shared by `mneme-datalog`, `ivm`, and `mneme-prolog`.
  3. `mneme_kernel::capability` — pure delegation-chain attenuation checker (`ReadOnly < SyncPull < SyncPush`, scope subset, monotonic expiry, depth ≤ 8) and tombstone G-Set CRDT merge/dominance rules consumed by `mneme-sync` and `mneme-api/src/federation`.
- Prove the core algebraic and security theorems in Lean 4 under `mneme-core/proofs/kernel/` (zero `sorry`s) and regenerate the proof ledger via `node scripts/verify-kernel-proofs.mjs --update` + `just proofs`.
