# Why

Subjective Logic cumulative fusion (`⊕`) assumes that fused opinions come from statistically independent evidence sources. In LLM-assisted and multi-agent workspaces, this independence assumption fails silently: an agent reads a compiled context containing memory record $A$, paraphrases or synthesizes it into record $B$, and another agent (or a later turn) cites both $A$ and $B$ as separate corroborating observations. Under naive cumulative fusion, repeated paraphrases of a single observation artificially drive belief $b \to 1$ and uncertainty $u \to 0$ ("LLM echo-chamber self-corroboration"), creating false high-confidence consensus from one underlying source.

Recording the exact causal `read_set` (which memory record IDs and compiled-context digests an agent or curator observed before authoring a new claim) and collapsing shared causal ancestors in the read-set DAG before Subjective Logic fusion lets Mneme compute the true effective independent sample size $N_{\text{eff}}$ and bound belief fusion to genuinely independent evidence.

# What Changes

- **Causal `read_set` lineage in `mneme-memory` (`mneme-core`):** Extend evidence/assertion provenance metadata with an optional deterministic `read_set: BTreeSet<RecordId>` (plus optional `context_digest`) capturing the causal ancestor records observed when producing a derived assertion or note.
- **Read-set DAG ancestor collapse & $N_{\text{eff}}$ (`mneme-core`):** Implement a pure, deterministic ancestor-collapse algorithm over the read-set DAG that identifies independent root evidence lineages, computes exact rational/fixed-point effective independent sample size $N_{\text{eff}} \le N$, and fuses Subjective Logic opinions using lineage-collapsed weights so $k$ paraphrases of 1 root source fuse with $N_{\text{eff}} = 1$.
- **Context compiler & MCP/CLI exposure (`mneme`):** Extend `mneme_compile_context` to emit `context_read_set` (sorted record IDs and context digest) alongside compiled context packets, propagate `--read-set` on memory write/promote paths, and surface `n_eff` and collapsed lineage diagnostics in belief inspection outputs.
