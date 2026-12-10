# Why

Building on the archived `add-scm-actual-causality-and-transportability` change (which introduced causal-skeleton Datalog conventions for preconditions, conjunctive blockers, and selection-diagram transportability), Mneme still lacks a formal Pearl Rung 2–3 graphical identifiability engine for causal assertions. In observational studies, performance telemetry, and incident postmortems, agents routinely conflate correlation with causation — failing to detect open confounding backdoor paths ($X \leftarrow Z \to Y$) or mistakenly conditioning on a collider ($X \to C \leftarrow Y$, or M-bias $X \leftarrow U_1 \to C \leftarrow U_2 \to Y$), which *introduces* selection bias rather than removing confounding.

Providing a deterministic `CausalGraph` d-separation and backdoor identifiability engine lets Mneme formally audit causal claims against recorded `causes`, `confounds`, `intervenes_on`, and `adjusted_for` relations, classifying each claim and computing minimal valid adjustment sets.

# What Changes

- **Pearl Rung 2–3 `CausalGraph` & d-separation engine (`mneme-core`):** Implement a deterministic graphical causal engine supporting `causes(X, Y)`, `confounds(Z, X, Y)` (bidirectional latent/observed confounding), `intervenes_on(I, X)`, and `adjusted_for(Claim, Z)` relations, with exact Bayes-ball / d-separation reachability and Pearl's Backdoor Criterion.
- **Identifiability classification (`mneme-core`):** Classify every causal assertion $(X \to Y)$ as:
  1. `IdentifiedInterventional` (backed by a valid `intervenes_on` / randomized or controlled `do(X)`),
  2. `IdentifiedBackdoorAdjusted` (observed adjustment set $Z$ blocks all backdoor paths without opening colliders or adjusting on descendants of $X$),
  3. `Confounded` (returning concrete open backdoor path witnesses and minimal valid adjustment sets, if any exist), or
  4. `SelectionBiased` (conditioning on a collider or descendant of a collider opened a previously blocked path, including M-bias structures).
- **CLI audit & Datalog rules (`mneme`):** Add `mneme memory causal-audit` and ship `examples/causal-identifiability-rules.json` for declarative Datalog causal-graph auditing.
