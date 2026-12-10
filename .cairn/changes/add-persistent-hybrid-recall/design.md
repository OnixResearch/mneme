# Design: Persistent Erasure-Fenced Hybrid Recall Engine

## 1. On-Disk Scope-Partitioned Index Layout

Store rebuildable recall indexes under `<workspace>/indexes/recall/<scope-blake3>/`:

- **`meta.bin`:** Canonical header binding `(schema_version, scope, revision_id, eligibility_generation, key_tree_stamp, analyzer_version, embedding_profile_digest, total_docs, avg_field_lengths, blake3_root)`.
- **`lexical/` (segmented BM25F inverted index):**
  - Immutable sorted term dictionary + delta-encoded posting lists (`(doc_ordinal: u32, field_mask: u8, tf: u16)`) with block-max WAND upper bounds for sub-millisecond top-K pruning.
  - Incremental writes append a small delta segment (`O(changed docs)`) per committed revision; bounded background compaction merges segments when count exceeds `16`.
  - Document-length table and global DF table update incrementally in `O(changed terms)`.
- **`vectors/` (persistent quantized ANN + exact rescore shards):**
  - Chunk vectors keyed by `(source_id, revision_id, chunk_index)` stored as `int8` scalar-quantized (or binary + `int8`) codes with optional HNSW/IVF-flat routing graph per scope, plus compressed `f32` residuals for top-`M` exact cosine rescoring.
  - Supports `>= 250,000` chunks per scope within bounded RSS via streaming/chunked disk reads (no `unsafe` mmap required).

## 2. Erasure-Barrier & Scope Isolation Invariants

Every disk index file is strictly **rebuildable projection state**, never canonical authority:

1. **Per-scope isolation:** Separate directories and posting/IDF statistics per scope ensure zero cross-scope DF/IDF leakage and allow per-scope encryption at rest using the scope's existing key tree.
2. **Fail-closed generation fencing:** Before serving any hit, verify `(eligibility_generation, key_tree_stamp)` against live workspace metadata under the existing `pinned::Fence` custody check.
3. **Hard forget cleanup:** Whenever `eligibility_generation` advances or a scope key is punctured, the old generation's index directory is atomically marked tombstoned and unlinked before the next recall builds a clean post-erasure index. Forgotten documents never contribute to DF/IDF statistics, BM25 lengths, or ANN graph edges.

## 3. Deterministic Long-Query Salient Planning

For queries exceeding `4,096` bytes (up to a hard `64 KiB` safety cap):

1. Tokenize and stem the query in one linear pass (`O(len)`).
2. Deduplicate and rank query terms deterministically by corpus rarity (`IDF` from the scope's lexical index, deterministic lexicographic tie-breaking) and keep the top `K_max = 128` salient terms (plus optional top-scoring passage windows for dense embedding).
3. Disclose exact `original_bytes`, `selected_terms`, and `truncated_query: true` inside `RecallDiagnostics.query_budget` so callers always see bounded query selection transparently.

## 4. Hybrid Fusion & Reranking Calibration

- Separate the legacy local character-trigram vector arm from learned dense embeddings so trigram noise never degrades fused ranking.
- Fuse BM25F (with block-max WAND top-`K`) and dense vector candidates via calibrated convex / weighted RRF fusion, followed by optional bounded local reranking (`#85` catalytic / cross-encoder reranker).
- Preserve exact determinism: fixed-point integer/rational tie-breaking by `RecordId` at every stage.
