# Design: Structural Causal Models, Actual Causality, & Transportability (`mneme.causal-skeleton` v2)

## 1. Structured Causal-Skeleton Conventions (Zero Storage-Format Break)
- Built over existing `Entity` and `Relation` records (all mined relations remain `proposed`):
  - `implements(Hypothesis, Mechanism)`
  - `precondition(Mechanism, Condition)`
  - `causes_failure(Mechanism, FailureMode)`
  - `mitigates(Intervention, BlockerOrFailure)`
  - `enables(Intervention, Condition)` & `invalidates(Intervention, Condition)` (encoding `do(X)` intervention side-effects)
  - `verdict_context(Verdict, Condition, state)` (`satisfied` | `violated` | `unknown`) & `target_context(Context, Condition, state)`

## 2. Formal Datalog Derivations (`examples/causal-skeleton-rules.json`)
1. **Precondition-Validity Separation:**
   - `untested_precondition(V, H, C)`: `falsifies(V, H)`, `implements(H, M)`, `precondition(M, C)`, and `verdict_context(V, C, "violated")`.
   - `valid_refutation(V, H)`: `falsifies(V, H)` with stratified negation `not any_violated_precondition(V, H)` (requiring explicit precondition satisfaction).
2. **HP-Grounded Sufficient Intervention:**
   - `remaining_blocker(H, X, B2)`: `denied_because(H, B2)` with `not mitigates(X, B2)`.
   - `intervention_conflict(H, X, C)`: `implements(H, M)`, `precondition(M, C)`, `invalidates(X, C)`.
   - `ready_retest_candidate(H, X)`: `H` has at least one mitigated blocker via `X`, `not has_remaining_blocker(H, X)`, `not has_intervention_conflict(H, X)`, and `not retested_with(H, X)`.
3. **Selection-Diagram Transportability:**
   - Identify differing context variables (`active_s_node(V, TargetCtx, C)`) where `verdict_context` and `target_context` disagree; `verdict_transports(V, M, TargetCtx)` holds iff no `active_s_node` reaches a `precondition` or `failure_mode` of `M`.

## Verification Plan
- Extend `fixtures/oracle-verdicts/workspace-command.json` + CLI integration tests with 3 adversarial scenarios:
  1. Conjunctive blockers $\{B_1, B_2\}$ with $X_1$ mitigating only $B_1$ → `0` `ready_retest_candidate` rows and exact `remaining_blocker(H, X1, B2)`.
  2. $X$ mitigates $B_1$ while `invalidates(X, C)` on `precondition(M, C)` → blocked with `intervention_conflict(H, X, C)`.
  3. Falsification under violated vs satisfied precondition → 100% separation between `untested_precondition` and `valid_refutation`; context shift affecting a precondition blocks `verdict_transports`.
