# Why

Mneme's retrieval layer currently suffers from three concrete, benchmark-verified ceilings recorded in `docs/benchmarks.md`:

1. **10–15× lexical latency overhead vs raw BM25:** `mneme-lexical` takes `3,606 ms` vs `347 ms` on OBLIQ Twitter (`72k` docs) and `240.9 ms` vs `16.3 ms` on OBLIQ Math because `CachedIndex` (`mneme-recall/src/engine.rs`) is purely in-memory and rebuilt from scratch on every cold CLI/MCP invocation or `eligibility_generation` advance.
2. **Non-persistent, capped, weak semantic recall:** Semantic embeddings (`mneme-recall/src/semantic.rs`) live only in ephemeral memory, hard-cap at `16,384` chunks (`DEFAULT_NOMIC_MAX_CHUNKS`), execute brute-force exact cosine scans, and the opt-in local trigram vector arm still ranks **below lexical alone** on LongMemEval_S, held-out SciFact, and all OBLIQ tasks.
3. **Hard 4,096-byte query-length cliff:** `95 / 512` OBLIQ Writing queries fail outright (`result: incomplete`) solely because queries exceeding `4,096` bytes are refused instead of planned via bounded salient-term or chunked query extraction.

Moving to a persistent, scope-partitioned, erasure-fenced disk index (BM25F inverted posting lists + quantized/HNSW vector shards) with incremental delta updates and bounded long-query planning closes both the latency and ranking gaps by 10×–100× without weakening Mneme's zero-leakage forgetting guarantees.

# What Changes

- **Persistent, scope-partitioned, erasure-fenced lexical index (`mneme-core`):** Persist BM25F inverted posting lists, term-frequency statistics, and document lengths per `(scope, eligibility_generation)` on disk with incremental revision-delta commits (O(changed docs)) and atomic wipe/rebuild on any erasure-generation bump or key-tree puncture.
- **Persistent quantized/ANN vector shards (`mneme-core`):** Persist semantic chunk embeddings (e.g., Nomic / Qwen / BGE pinned local profiles) in erasure-fenced on-disk quantized shards (`int8` / binary + exact `f32` top-`M` rescore, or bounded HNSW/IVF-PQ) removing the `16,384`-chunk exact-scan cap while preserving exact scope/erasure isolation.
- **Calibrated hybrid fusion & reranking (`mneme-core`):** Combine persistent BM25F lexical hits with persistent dense vector hits and optional local cross-encoder / catalytic reranking (`#85`), replacing the underperforming trigram default in fused mode.
- **Long-query salient planning (`mneme-core`):** Replace hard refusal above `4,096` bytes with deterministic, bounded IDF-weighted salient-term / multi-window query planning (with explicit `query_budget` disclosure in `RecallDiagnostics`), capped at a safe upper input bound (`<= 64 KiB`).
- **Benchmark verification (`mneme`):** Re-run LongMemEval_S, LMEB (6 tasks), BEIR SciFact, and all 3 OBLIQ-Bench tasks through `mneme eval benchmark` and record verified latency + nDCG@10/Recall@100 gains.

# Kill Gate & Non-Claims

- **Pre-registered adoption gate:**
  - **Latency:** Warm recall `<= 5 ms` p50 and cold-process recall `<= 15 ms` p50 at `100,000` notes; OBLIQ Math & Twitter lexical p50 within `<= 1.5×` of raw BM25 (eliminating the `10–15×` gap).
  - **Query completeness:** `512 / 512` OBLIQ Writing queries complete (`0` query-bound failures).
  - **Ranking quality:** Persistent hybrid (BM25F + dense vector + rerank) strictly outperforms lexical-only `mneme-lexical` on LongMemEval_S, held-out SciFact, and OBLIQ Math/Writing under identical workspace/erasure constraints.
  - **Erasure integrity:** Zero leaked terms, document counts, IDF stats, or vector neighbors after `forget` + restart across all retention/erasure tests.
- **Non-claims:** Does not introduce remote/cloud embedding APIs by default; all indexing remains strictly local, rebuildable from one committed workspace revision, and subordinate to `mneme-kernel` visibility rules.
