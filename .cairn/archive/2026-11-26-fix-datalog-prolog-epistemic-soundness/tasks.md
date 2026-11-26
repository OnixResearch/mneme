# Tasks

## Phase 1 — DBSP IVM Soundness & Bounds (`mneme-datalog`)
- [x] Thread caller `Budget` through `engine::build_fact_data_with` and `merge_fact_contents` (`engine.rs:4046-4150`), checking `budget.is_active()` before committing refreshed rows so timeouts never promote truncated premises to `Accepted`.
- [x] Gate `ivm::step_negatives` and `ivm::step_aggregate_head` on `CoverageStatus::Complete` before component stepping (`ivm.rs:120-133, 205-246, 624-640, 842-852`).
- [x] Fix `ivm::populate_refreshed_component_rows` (`ivm.rs:1028-1067`) to merge supports and epistemic upgrades across all recursive rounds rather than stopping on the first positive round.
- [x] Support 0-positive-atom rules in `ivm::RuleState::step_positive_joins` (`ivm.rs:142-144`) so negation/aggregate retractions emit `-1` deltas cleanly.
- [x] Enforce `step_limits` and charge `self.total_work` inside `ReplSession::sync_after_rule_change` (`repl.rs:449-454`, `ivm.rs:535-583`) instead of `u64::MAX`/`usize::MAX`.

## Phase 2 — Epistemic Annihilator & Fact Admission Parity (`mneme-datalog`, `mneme-prolog`)
- [x] Exclude `EpistemicStatus::Rejected` (`ZERO`) facts from positive matching, stratified negation blocking, aggregate inputs, and Why-Not satisfied checks across `engine.rs`, `freejoin.rs`, `ivm.rs`, and `provenance.rs`.
- [x] Apply `record_epistemic_status` consistently in `load_assertion_fact`, `load_evidence_fact`, and `load_source_fact` (`engine.rs:839-843, 935, 1016`).
- [x] Filter `mneme-prolog/src/snapshot.rs` (`canonical_facts`, `push_assertion_vault_fact`) by `accepted_decision`, `assertion_has_current_basis`, `suppression_for`, and live subject record, and carry `epistemic` + `support_truncated` through `SelectedRow` and `InputImage::content_digest()`.

## Phase 3 — Federated Barriers, Why-Not Honesty & Tests
- [x] Extend `Service::verify_build_barriers` (`mneme-datalog/src/lib.rs:1223-1262`) to verify `eligibility_generation` and pinned revision invariants on all attached vaults.
- [x] Fix `provenance::partition_branch_literals` (`provenance.rs:559, 883-934`) to expand all missing ground derived conjuncts within budget or mark `exhaustive: false` on truncation.
- [x] Add regression tests covering every fix above and run `just rust-check`, `just octet`, and `octet-all` in `mneme-core` plus `just check` in `mneme`.
