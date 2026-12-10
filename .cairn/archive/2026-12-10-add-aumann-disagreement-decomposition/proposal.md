# Why

When two agents, branches, or scopes `(V_A, V_B)` reach conflicting conclusions about the same proposition, simply reporting "conflict" does not tell a human or coordinator *why* they disagree or how to resolve it. By Aumann's Agreement Theorem, two rational agents sharing the same priors, rules, and operating regime cannot persistently disagree once their private information is pooled: either they hold different evidence (`InformationalResolvable`), they rely on incompatible axioms/preferences/trust weights (`AxiomaticIrreducible`), or their claims apply to incompatible operating regimes (`RegimeDivergent`).

Making Aumann disagreement decomposition executable across any two pinned Mneme views/branches/scopes `(V_A, V_B)` lets agents automatically isolate the exact symmetric evidence delta `(E_A \ E_B, E_B \ E_A)` and run a pooled ASPIC+ re-evaluation to classify and resolve disputes deterministically.

# What Changes

- **Executable Aumann disagreement decomposition (`mneme-core`):** Given two pinned views/branches/scopes `(V_A, V_B)` and a target proposition/claim, compute the exact lineage-aware symmetric evidence delta `(E_A \ E_B, E_B \ E_A)` (deduplicating shared causal roots via `read_set`), evaluate the pooled evidence set `E_A ∪ E_B` under calibrated trust discounting and ASPIC+ argumentation semantics, and classify the dispute as:
  1. `InformationalResolvable` (pooling evidence resolves the disagreement into a single justified conclusion, identifying the decisive private evidence items),
  2. `AxiomaticIrreducible` (disagreement persists even on identical pooled evidence due to conflicting preference orderings, strict rules, or incompatible prior/trust policies), or
  3. `RegimeDivergent` (the two views operate under non-overlapping `ValidityEnvelope`s or divergent world-state facts).
- **CLI inspection (`mneme`):** Add `mneme memory decompose-disagreement` accepting two views/branches/scopes/revisions `(V_A, V_B)` and a claim identifier, returning the classification, symmetric evidence delta, and pooled ASPIC+ verdict.
