# Tasks

## Engine (OnixResearch/mneme-core)
- [x] Implement `CausalGraph` in `crates/mneme-memory` (or `crates/mneme-datalog`) supporting `causes`, `confounds` (observed and latent), `intervenes_on`, and `adjusted_for` relations with cycle detection.
- [x] Implement exact Bayes-ball d-separation, backdoor graph $G_{\underline{X}}$ path-witness extraction, and minimal valid adjustment set computation over observable non-descendants of $X$.
- [x] Implement the 4-way causal assertion classifier (`IdentifiedInterventional`, `IdentifiedBackdoorAdjusted`, `Confounded`, `SelectionBiased`) detecting both direct collider conditioning and M-bias.
- [x] Add unit tests covering classic confounding ($X \leftarrow Z \to Y$), backdoor adjustment, interventional `do(X)`, unobservable confounding, collider bias, M-bias, and mediator/descendant conditioning.

## App (OnixResearch/mneme)
- [x] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [x] Wire `mneme memory causal-audit` (`--scope`, `--claim`, `--json`) in `crates/mneme-cli`.
- [x] Ship `examples/causal-identifiability-rules.json` demonstrating declarative causal-graph auditing and validate it under `mneme memory query`.
- [x] Add end-to-end CLI tests verifying `IdentifiedInterventional`, `IdentifiedBackdoorAdjusted`, `Confounded` (with minimal adjustment sets), and `SelectionBiased` (M-bias) outputs.
