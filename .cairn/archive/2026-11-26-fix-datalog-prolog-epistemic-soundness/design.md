# Design: Fix Datalog, DBSP IVM, & Prolog Epistemic Soundness

## Invariants Restored

1. **No Silent Epistemic Promotion:** A partial, timed-out, or truncated premise evaluation MUST NEVER fold to `EpistemicStatus::Accepted`. Every `FactData` refresh shares the caller's `Budget` and checks `budget.is_active()` before committing to `store.rows`.
2. **Uniform `Rejected` (`ZERO`) Annihilator Semantics:** Records with `EpistemicStatus::Rejected` are never eligible to satisfy positive atoms, block stratified negation (`not p(X)`), or enter aggregate multisets (`count`/`sum`/`min`/`max`). `record_epistemic_status` is consulted uniformly across entity, relation, document, derivation, assertion, evidence, and source loaders.
3. **Coverage-Gated Non-Monotonic Evaluation:** `ivm::advance_view` and `ivm::rebuild_components` compute/propagate `CoverageStatus` per component *before* evaluating negative literals or aggregates; incomplete extents fail closed by skipping non-monotonic firing and reporting non-exhaustive coverage identically to `engine.rs`.
4. **Datalog ↔ Prolog Admission & Provenance Parity:** `mneme-prolog/src/snapshot.rs` filters `canonical_facts` and `push_assertion_vault_fact` through the same admissibility rules (`accepted_decision`, `assertion_has_current_basis`, `!suppression_for`, live subject). `SelectedRow` carries `epistemic` and `support_truncated`, refuses silent promotion of `Proposed`/`Rejected` rows into unqualified `relation(...)` facts (or explicitly tags them with epistemic status), and includes them in `InputImage::content_digest()`.
5. **Bounded & Exact DBSP IVM:**
   - `populate_refreshed_component_rows` merges supports and `EpistemicStatus::union` across *all* rounds `0..=max_round`, never locking a key on round 0.
   - `RuleState::step_positive_joins` handles 0-positive-atom rules via a unit `ZSet` (`{ () => +1 }`) so negation/aggregate retractions emit `-1` deltas cleanly.
   - `sync_after_rule_change` runs under `step_limits` and charges `self.total_work`.
6. **Multi-Vault Barrier & Why-Not Honesty:**
   - `Service::verify_build_barriers` checks `eligibility_generation` and pinned revision invariants across every attached vault in `build.context.vaults`.
   - `partition_branch_literals` either expands all missing ground derived conjuncts under the Why-Not budget or explicitly sets `exhaustive = false` when conjuncts are truncated.

## Verification Plan

- Regression unit/integration tests in `mneme-core/crates/mneme-datalog` and `crates/mneme-prolog` covering:
  - Forced timeout mid-`build_fact_data_with` (must abort with limit status, zero `Accepted` promotion).
  - `ReplSession` with `incomplete_extents` on negated & aggregate rules during `add_rule` and `advance_to_revision`.
  - `Rejected` `falsifies` relation in `oracle-verdict-rules.json` (must not suppress `open_hypothesis` or inflate aggregates); `properties.status = "proposed"|"rejected"` on assertion/evidence/source records.
  - Prolog rejecting withdrawn/unbacked/unaccepted assertions and preserving `Proposed` epistemic tags from Datalog.
  - Recursive graph where round-0 produces `Proposed` and round-1 produces `Accepted` (`advance_to_revision` == fresh `Service::build`).
  - 0-positive-atom negated rule retracting when blocker is committed.
  - Attached-vault retention barrier invalidating cached federated `Build`.
  - Multi-conjunct missing derived rule reporting accurate `exhaustive` status.
