# Design: Executable Aumann Disagreement Decomposition

## Pinned View Inputs `(V_A, V_B)`

A view handle `ViewRef` pins an exact immutable snapshot of a scope, branch, or historical revision (`(scope, revision)` or `(branch, head_digest)`). Operating strictly on pinned views guarantees read-only determinism and prevents race conditions during decomposition.

## Decomposition Pipeline

Given `(V_A, V_B)` and a target proposition $P$:

1. **Per-View Justification Extraction:** Evaluate $P$ independently in $V_A$ and $V_B$, collecting each view's supporting/attacking evidence sets $(E_A, E_B)$, active `ValidityEnvelope`s, world-state bindings, and ASPIC+ grounded/preferred status. If both views agree on $P$, return `Agreed`.
2. **Regime Compatibility Check:** Compare the active world-state facts and `ValidityEnvelope`s constraining $P$ in $V_A$ vs $V_B$. If the two views hold conflicting live world-state facts for predicates referenced by $P$'s arguments (or disjoint validity envelopes), classify as `RegimeDivergent` and emit the exact diverging regime keys `(key, val_A, val_B)`.
3. **Lineage-Aware Symmetric Evidence Delta:**
   - Compute $\Delta_{A \setminus B} = E_A \setminus E_B$ and $\Delta_{B \setminus A} = E_B \setminus E_A$ keyed by canonical content/record digest.
   - Collapse `read_set` echoes (from `add-read-set-lineage-independence`) so paraphrased copies of shared root evidence are not misreported as novel private information.
4. **Pooled ASPIC+ Re-Evaluation:**
   - Form the pooled evidence set $E_{\text{pool}} = E_A \cup E_B$ with calibrated trust discounting (from `add-calibrated-trust-discounting`) applied uniformly.
   - Re-evaluate $P$ under both views' rule/preference sets on $E_{\text{pool}}$:
     - If both views converge to the same justified verdict on $E_{\text{pool}}$, classify as `InformationalResolvable`, reporting the pooled verdict and the minimal decisive subset of $\Delta_{A \setminus B} \cup \Delta_{B \setminus A}$ that flipped the losing view.
     - If disagreement persists even when both views condition on identical $E_{\text{pool}}$ (e.g., conflicting strict axioms, reversed ASPIC+ preference orderings, or incompatible trust overrides), classify as `AxiomaticIrreducible`, surfacing the exact conflicting rules/preferences.

## CLI Surface (`mneme memory decompose-disagreement`)

`mneme memory decompose-disagreement --view-a <scope[@rev]> --view-b <scope[@rev]> --claim <id> [--json]` outputs:
- Dispute class: `Agreed` | `InformationalResolvable` | `AxiomaticIrreducible` | `RegimeDivergent`.
- Symmetric evidence delta `(E_A \ E_B, E_B \ E_A)` with collapsed root IDs.
- Pooled ASPIC+ outcome and decisive evidence / conflicting axioms / diverging regime keys.
