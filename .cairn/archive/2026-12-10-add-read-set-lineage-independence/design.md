# Design: Read-Set Lineage Tracking & Independent Sample Size (`N_eff`)

## Causal Read-Set Model

Every assertion, derived observation, or agent-authored memory record may carry an explicit causal `read_set`:

- `read_set: BTreeSet<RecordId>` — the exact set of memory records present in the author's compiled context or explicitly read prior to writing the record.
- `context_digest: Option<ContentDigest>` — the BLAKE3 digest of the `mneme_compile_context` packet from which `read_set` was captured, enabling tamper-evident auditability.
- Records authored from external sensors, tests, or deterministic oracles with no memory ancestors have an empty `read_set` and act as independent root observations.

Read-set edges `child -> parent` form a directed graph. Because record IDs are committed monotonically in workspace history, valid lineage graphs are acyclic; any cycle introduced via malformed or adversarial imports is detected and broken deterministically by refusing cyclic self-corroboration (treating the strongly connected component as a single collapsed lineage).

## Ancestor Collapse & Effective Sample Size (`N_eff`)

Given a set of candidate evidence items $E = \{e_1, \dots, e_n\}$ supporting or attacking a claim:

1. **Transitive Ancestor Closure:** For each item $e_i \in E$, compute its transitive ancestor root set $R(e_i) \subseteq V_{\text{root}}$ by walking `read_set` edges to maximal-depth roots (records with empty `read_set`, or the item itself if its `read_set` is empty).
2. **Lineage Overlap Graph & Collapse:**
   - If $e_j$ has $e_i$ as a transitive ancestor ($e_i \in \text{Anc}(e_j)$), $e_j$ adds zero independent evidence weight over $e_i$ unless $e_j$ also introduces a disjoint external root $r \notin R(e_i)$.
   - For general DAG overlap, each root $r \in \bigcup_i R(e_i)$ carries unit total weight distributed across the items that descend from $r$, yielding a deterministic per-item independent weight $w_i \in [0, 1]$ (represented in exact scaled fixed-point arithmetic, e.g., $10^{-6}$ units) such that:
     $$N_{\text{eff}}(E) = \sum_{i=1}^n w_i \le \left|\bigcup_{i=1}^n R(e_i)\right| \le n.$$
   - Specifically, when $k$ paraphrases all descend solely from root $r_0$, $R(e_1) = \dots = R(e_k) = \{r_0\}$, so $N_{\text{eff}} = 1$ regardless of $k$.
3. **Lineage-Collapsed Subjective Logic Fusion:**
   - Each evidence item's opinion $\omega_i = (b_i, d_i, u_i, a_i)$ is discounted by its independence weight $w_i$ (or collapsed per independent root cluster via averaging fusion before cumulative fusion across disjoint clusters), preserving the Subjective Logic simplex invariant $b + d + u = 1$ and $b, d, u \in [0, 1]$.
   - Exact fixed-point arithmetic guarantees bit-for-bit determinism across architectures and platforms.

## Context Compiler Integration

`mneme_compile_context` (in `mneme-mcp` and `mneme-cli`) already assembles a bounded context packet from recalled records. This change adds a structured `context_read_set` field to the compiled context response:

```json
{
  "context_read_set": {
    "record_ids": ["rec_...", "rec_..."],
    "context_digest": "blake3:..."
  }
}
```

Agents and tools pass `context_read_set` back when recording derived claims so causal lineage is captured automatically without manual bookkeeping.

## Invariants & Edge Cases

- **Echo-chamber invariance:** Appending $k$ paraphrased copies descending from the same root record leaves fused belief and $N_{\text{eff}}$ bounded by the single root's weight.
- **Backward compatibility:** Legacy records without a `read_set` field deserialize with `read_set: BTreeSet::new()` and behave as independent roots.
- **Determinism:** Ancestor traversal and cluster ordering use `BTreeSet`/`BTreeMap` keyed by canonical `RecordId`, eliminating hash-order nondeterminism.
