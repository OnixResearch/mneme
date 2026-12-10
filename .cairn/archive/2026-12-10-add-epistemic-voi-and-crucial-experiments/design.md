# Design: Epistemic Debt, Fragility & Exact Rational VOI Planner

## Epistemic Debt & Fragility Scoring

For each active claim $c$ in the workspace derivation/support graph:

1. **Antichain Support Width:** From the claim's derivation/justification DAG, extract minimal supporting premise sets (antichains). A claim supported by a single minimal cut premise (width $1$) has higher structural fragility than one with disjoint independent proofs.
2. **Uncertainty, Conflict & $N_{\text{eff}}$:** Pull the claim's calibrated, lineage-collapsed Subjective Logic opinion $(b, d, u, a)$ and effective independent sample size $N_{\text{eff}}$ (from `add-read-set-lineage-independence` and `add-calibrated-trust-discounting`), plus any active `MetricBound` contradiction penalty (from `add-quantitative-bound-contradictions`).
3. **Downstream Blast Radius & Hard-Core Classification:**
   - Compute `blast_radius(c)` as the count (or weighted sum) of downstream active assertions, plans, and deliverables transitively depending on $c$.
   - Classify $c$ as `HardCore` when `blast_radius(c)` exceeds a configurable threshold (or $c$ lies in a minimal cut set for a top-level goal) and `ProtectiveBelt` otherwise.
4. **Exact Fixed-Point Debt Score:**
   $$\text{Debt}(c) = \text{Fragility}(u, \text{conflict}, N_{\text{eff}}, \text{antichain\_width}, \text{bound\_contradictions}) \times (1 + \text{blast\_radius}(c))$$
   computed in exact `i128` rational/scaled arithmetic with deterministic tie-breaking by `RecordId`.

## Exact Rational Value-of-Information (VOI) Planner

Given a set of candidate experiments/oracles $X = \{x_1, \dots, x_m\}$, where each candidate $x$ declares:
- `target_claims`: set of claims or `MetricBound`s whose uncertainty/contradiction $x$ can adjudicate,
- `oracle_producer`: producer ID whose calibrated trust opinion determines the expected post-experiment uncertainty reduction $\Delta \text{Debt}(x)$,
- `cost`: strictly positive exact integer cost (`cost > 0`, e.g., wall-clock seconds, GPU-minutes, or abstract budget units).

The planner evaluates exact rational VOI:

$$\text{VOI}(x) = \frac{\text{expected\_reduction}(x) \times \text{downstream\_impact}(x)}{\text{cost}(x)}$$

using exact cross-multiplication (`num_a * den_b` vs `num_b * den_a` in `i128`) so ranking is completely free of floating-point rounding nondeterminism. Candidates targeting `HardCore` assumptions with high `expected_reduction / cost` naturally surface as "crucial experiments".

## CLI Surface (`mneme memory plan-experiments`)

`mneme memory plan-experiments [--scope <scope>] [--budget <cost>] [--limit <n>] [--json]` outputs:
- Top fragile claims with `HardCore` / `ProtectiveBelt` classification, `blast_radius`, `n_eff`, and debt components.
- Ranked crucial-experiment queue with exact rational VOI (`numerator/denominator`), expected debt reduction, cost, and targeted claims/contradictions.
