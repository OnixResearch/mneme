# Tasks

## Phase 1 — Causal-Skeleton v2 Conventions & Rule Bundle (`mneme`)
- [x] Document `mneme.causal-skeleton` v2 relations (`implements`, `precondition`, `causes_failure`, `enables`, `invalidates`, `verdict_context`, `target_context`) in `docs/oracle-verdicts.md` (preserving v1 compatibility).
- [x] Author checked-in `examples/causal-skeleton-rules.json` deriving `valid_refutation`, `untested_precondition`, `remaining_blocker`, `intervention_conflict`, `ready_retest_candidate`, and `verdict_transports` within default Datalog work limits.

## Phase 2 — Adversarial Fixtures & Verification
- [x] Extend `fixtures/oracle-verdicts/workspace-command.json` and `mneme-cli` tests with conjunctive-blocker, precondition-invalidating intervention, violated-precondition refutation, and transportability scenarios.
- [x] Verify `just check` and `cargo test --locked -p mneme-cli --test cli oracle_verdict_` pass cleanly.
