# Design: Pearl Rung 2–3 Causal Backdoor Identifiability Engine

## Graph Model & Structured Relations

A `CausalGraph` is constructed deterministically from structured workspace relations (compatible with `add-scm-actual-causality-and-transportability`):

- `causes(U, V)` — directed causal edge $U \to V$.
- `confounds(Z, X, Y)` — common cause $Z$ with directed edges $Z \to X$ and $Z \to Y$ (or latent bidirected arc $X \leftrightarrow Y$ when $Z$ is marked unobserved/latent, which cannot be placed in an adjustment set).
- `intervenes_on(EvidenceId, X)` — marks that evidence `EvidenceId` performed an interventional `do(X)` mutating the graph $G_{\overline{X}}$ (removing incoming edges into $X$).
- `adjusted_for(ClaimId, Z)` — records that the observational estimate supporting `ClaimId` conditioned on variable $Z$.

Graphs are validated for acyclicity on directed `causes` edges; cyclic causal declarations fail closed with a `CyclicCausalGraph` diagnostic.

## Exact d-Separation & Backdoor Criterion

For a causal assertion $X \to Y$ with declared adjustment set $Z = \{z : \text{adjusted\_for}(\text{Claim}, z)\}$:

1. **Interventional Short-Circuit:** If the claim is backed by an active `intervenes_on(_, X)` experiment (with no post-treatment selection collider opened), classify as `IdentifiedInterventional`.
2. **Descendant Check:** Compute $\text{Desc}(X)$ in $G$. Conditioning on any $z \in Z \cap \text{Desc}(X)$ (e.g., a mediator or outcome descendant) invalidates backdoor adjustment and is flagged explicitly.
3. **Backdoor Graph $G_{\underline{X}}$:** Construct the mutilated graph removing all outgoing directed edges from $X$. Any path between $X$ and $Y$ in $G_{\underline{X}}$ is a backdoor path (starts with an arrow into $X$).
4. **Exact d-Separation (Bayes-Ball) & Path Witness Extraction:**
   - Check whether $Z$ d-separates $X$ and $Y$ in $G_{\underline{X}}$.
   - Distinguish between:
     - **Opened Collider / Selection Bias:** A backdoor path that is *blocked* under $Z = \emptyset$ (contains a collider $A \to C \leftarrow B$) becomes *active* because $C \in Z$ or $\text{Desc}(C) \cap Z \ne \emptyset$ (classic collider bias and M-bias $X \leftarrow U_1 \to C \leftarrow U_2 \to Y$). Classify as `SelectionBiased` with the exact opened collider witness.
     - **Unblocked Confounding:** An open backdoor path exists in $G_{\underline{X}}$ under $Z$ without an opened collider. Classify as `Confounded`, returning canonical open backdoor path witnesses and minimal valid adjustment sets (computed over observable non-descendants of $X$ within bounded graph size).
   - If all backdoor paths are blocked by $Z$ and no descendant of $X$ is in $Z$, classify as `IdentifiedBackdoorAdjusted`.

## CLI & Rule Bundle Surface

- `mneme memory causal-audit [--scope <scope>] [--claim <id>] [--json]` inspects causal claims in scope, printing each claim's classification (`IdentifiedInterventional`, `IdentifiedBackdoorAdjusted`, `Confounded`, `SelectionBiased`), witness paths, and minimal adjustment sets.
- `examples/causal-identifiability-rules.json` provides a self-contained declarative Datalog bundle exposing `causes`, `confounds`, `intervenes_on`, and `adjusted_for` patterns alongside `examples/causal-skeleton-rules.json`.
