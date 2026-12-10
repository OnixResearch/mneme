# Tasks

## Engine (OnixResearch/mneme-core)
- [x] Implement Epistemic Debt / Fragility scoring in `crates/mneme-memory` combining minimal support antichains, calibrated Subjective Logic uncertainty/conflict, `N_eff`, active `MetricBound` contradictions, and transitive downstream blast radius.
- [x] Implement `HardCore` vs `ProtectiveBelt` assumption classification based on blast radius and minimal-cut membership.
- [x] Implement the exact rational (`i128`) VOI planner ranking candidate experiments/oracles by `expected_reduction * downstream_impact / cost` with deterministic tie-breaking and optional budget-constrained greedy selection.
- [x] Add unit and property tests verifying exact rational ranking stability, `HardCore` prioritization over `ProtectiveBelt` at equal cost, sensitivity to `N_eff` and bound contradictions, and zero-cost/overflow fail-closed handling.

## App (OnixResearch/mneme)
- [x] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [x] Implement `mneme memory plan-experiments` (`--scope`, `--budget`, `--limit`, `--json`) in `crates/mneme-cli`.
- [x] Expose experiment candidate descriptors and VOI planner results via MCP/JSON schemas for autonomous research loops.
- [x] Add end-to-end CLI tests verifying that a workspace with an unverified `HardCore` assumption and a `MetricBound` contradiction ranks the resolving crucial experiment first.
