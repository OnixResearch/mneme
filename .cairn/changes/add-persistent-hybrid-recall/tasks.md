# Tasks

## Engine (`OnixResearch/mneme-core`)
- [ ] Design and implement the scope-partitioned, BLAKE3-verified segmented BM25F disk index with block-max WAND pruning and `O(changed)` revision-delta updates in `crates/mneme-recall`.
- [ ] Wire fail-closed `(eligibility_generation, key_tree_stamp)` custody checks and atomic wipe-on-erasure cleanup so forgotten sources leave zero residual postings, IDF stats, or doc lengths.
- [ ] Implement persistent quantized (`int8` + exact top-`M` rescore) + ANN vector shards in `crates/mneme-recall/src/shards.rs` and `semantic.rs`, lifting the `16,384`-chunk in-memory cap.
- [ ] Replace the hard `4,096`-byte query refusal with deterministic IDF-ranked salient-term / multi-window query planning (capped at `64 KiB`) with full `RecallDiagnostics` disclosure.
- [ ] Calibrate BM25F + dense vector + reranker fusion weights and add erasure-isolation, crash-recovery, and IDF-non-leakage regression tests.

## App (`OnixResearch/mneme`)
- [ ] Pin updated `mneme-core` with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Expose persistent index status, compaction, and warm/cold latency diagnostics in `mneme` CLI and `mneme-eval`.
- [ ] Re-run LongMemEval_S, LMEB (6 tasks), BEIR SciFact, and all 3 OBLIQ-Bench tasks (`512/512` Writing queries), verifying latency (`<= 1.5×` raw BM25, `<= 15 ms` cold at 100k) and hybrid ranking lift over lexical-only.
- [ ] Record full reproduced tables and artifact digests in `docs/benchmarks.md` and pass `just check` + `just rust-test`.
