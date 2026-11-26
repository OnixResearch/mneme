# Design: BM25F Fielded Lexical Retrieval & Deterministic Leiden Community Detection

## 1. `mneme-lexical-bm25f-v3` (`mneme-core/crates/mneme-recall/src/{model,lookup,engine}.rs`)
- Combine per-field length-normalized frequencies **before** BM25 saturation strictly inside the request-scoped `CachedIndex` (preserving scoped/forgotten statistics confinement):
  - `TitleOrLabel` ($w=2.5, b=0.4$): `entity.label`, `source.path-hint` (merged into owning `source:{id}:{rev}` — no duplicate doc!), doc title/H1, claim `subject`, BEIR `title`.
  - `HeadingOrSymbol` ($w=2.0, b=0.5$): Markdown/AsciiDoc headings, code symbol identifiers (with deterministic camelCase/snake_case sub-tokenization), claim `predicate`.
  - `BodyOrValue` ($w=1.0, b=0.75$): `source.content`, claim `value`, `episode.summary`, BEIR `text`.
  - `Metadata` ($w=0.4, b=0.25$): `entity.properties`, `entity-type`, `asserted_by`, `episode.actor`.
- Normalize by query ceiling $\sum_{t\in q}\text{IDF}(t)(k_1+1)$ to preserve exact-phrase precedence (`engine.rs:1556-1569`) and provide clean pre-RRF scores for Conformal Risk Control.
- Update `mneme-eval/src/benchmark/beir.rs:159` to pass BEIR `title` and `text` as distinct fields.

## 2. Deterministic CPM Leiden (`mneme/crates/mneme-desktop/src/model/leiden.rs`)
- Pure, zero-unsafe, zero-dependency implementation of Traag et al.'s 3-phase Leiden algorithm (local move → partition refinement → aggregation) under Constant Potts Model $H_{\text{CPM}} = \sum_c (e_c - \gamma\binom{n_c}{2})$, avoiding modularity's resolution limit and guaranteeing 100% internally connected communities.
- **Epistemic non-promoting edge weights:** `Accepted = 1.0`, `Proposed = 0.0` in `AllActive` (so proposed edges render as dashed cross-cluster bridges for review without collapsing accepted topics!) or `0.35` in `ProposedOnly`, `Rejected = 0.0`.
- **Determinism & bounds:** Canonical `RecordId` visit order and tie-breaks (`delta_H` desc, smallest member `RecordId` asc), `MAX_LEIDEN_ITERS = 16`, `MAX_LOCAL_MOVES = 4096`, tunable resolution $\gamma \in \{0.1, 0.25, 0.5\}$. Surface per-cluster internal density and cross-cluster `proposed_bridge_edges` in `ClusterGroupSummary`.

## Verification Plan
- **BM25F:** Beats `bm25-v2` on BEIR (SciFact/NFCorpus/FiQA), closes `-0.010` to `-0.042` gap on LongMemEval_S/LMEB, merges `path-hint` + body into 1 `max_items` slot, and keeps all 5 existing `ranking.rs` confinement/rarity/stem/phrase invariants bit-exact.
- **Leiden:** `proptest` across 500 random graphs confirms 100% BFS-connected communities; two 10-node cliques joined by 1 bridge yield 2 communities ($Q > 0.35$); adding 10 `Proposed` cross-edges leaves `Accepted` partition bit-identical; p99 $< 1\text{ ms}$ at `200/400` cap.
