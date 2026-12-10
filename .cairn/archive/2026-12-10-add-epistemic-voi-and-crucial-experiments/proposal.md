# Why

Agents running autonomous research or engineering loops face dozens of uncertain hypotheses, unresolved bound contradictions, and unverified assumptions, yet have finite compute and oracle budgets. Without a formal measure of epistemic fragility and Value of Information (VOI), agents waste budget re-running low-impact checks on peripheral "protective-belt" details while high-blast-radius "hard-core" assumptions rest on a single low-trust source ($N_{\text{eff}} = 1$) or unresolved contradiction.

Combining antichain support structure, calibrated Subjective Logic uncertainty/conflict, lineage-collapsed $N_{\text{eff}}$, and downstream dependency blast radius lets Mneme compute an exact rational Epistemic Debt / Fragility score and rank candidate experiments/oracles by Value of Information (`expected_reduction * downstream_impact / cost`), prioritizing crucial experiments that resolve maximum epistemic debt per unit cost.

# What Changes

- **Epistemic Debt & Fragility scorer (`mneme-core`):** Compute deterministic per-assertion fragility from (a) minimal support antichains (single-point-of-failure premises), (b) calibrated Subjective Logic uncertainty $u$ and conflict mass, (c) lineage-collapsed effective sample size $N_{\text{eff}}$, (d) unresolved `MetricBound` contradictions, and (e) transitive downstream blast radius in the derivation/dependency graph.
- **Exact rational VOI planner (`mneme-core`):** Rank candidate experiments/oracles using exact rational arithmetic (`expected_debt_reduction * downstream_impact / cost`), explicitly classifying target assumptions as `HardCore` (high blast radius / structural dependency root) vs `ProtectiveBelt` (localized / auxiliary assumption) following Lakatosian research-program structure.
- **CLI planner (`mneme`):** Add `mneme memory plan-experiments` to output the ranked crucial-experiment queue, epistemic debt breakdown, hard-core vs protective-belt tags, and expected VOI ratios.
