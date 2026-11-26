# Why

Post-merge verification audit of `mneme@73a3e41` and `mneme-core@f3b2653` revealed three major testing blind spots (`audit-methodology` B1, B3, B4, C4, C5):

1. **0 / 27 newly merged capabilities covered by `mneme-eval` (`just acceptance`):** `fixtures/evaluation/manifest.json` (109 suites) and `acceptance/required-capabilities.json` (72 capabilities) contain zero suites for any of the 27 freshly merged capabilities (`blake3-digest`, `bao-tree`, `zstd`, `fastcdc`, `workspace-verify`, `iroh-p2p-sync`, `rbsr-sync`, `convergent-capabilities`, `vault-federation`, `irpc-federation`, `free-join`, `provenance-semiring`, `datalog-mcp-repl`, `dbsp-datalog-ivm`, `inline-datalog`, `code-indexing`, `oracle-verdicts`, `global-workspace`, `aspen-backend`, `identifier-ingest`, `miner-contract`, `batch-import`, `derived-acquisition`, `pages-convert`, `metadata-projection`, `cluster-graph-explorer`). Several capabilities rely on just 1–2 CLI smoke tests.
2. **Zero property-based / differential testing or fuzzing on high-risk algebraic & wire surfaces:** Neither repo uses `proptest` or fuzz harnesses. Critical algebraic surfaces (`mneme-sync/src/capability/mod.rs` 1,727 LOC with 0 inline unit tests; `mneme-sync/src/rbsr/mod.rs` 1,381 LOC with 4 unit tests; `mneme-datalog/src/ivm.rs` 1,875 LOC with 0 inline unit tests; `outboard.rs` & `dedup.rs` bitflip/boundary handling; Preserves/tree-sitter/EPUB/iRPC parsers) lack randomized invariant coverage.
3. **Zero automated performance / regression benchmarks:** Claims for Free Join (`23.6×`–`65×`), DBSP IVM, FastCDC/Zstd compression ratio, RBSR $O(\Delta \log N)$ bandwidth, and 10k-note save latency live only in static markdown docs (`docs/datalog-evaluation.md`, `docs/benchmarks.md`) with zero `[[bench]]` targets.

# What Changes

- Add deterministic `mneme-eval` acceptance suites covering the core user-facing and wire-format capabilities merged in the swarm waves, and establish an explicit eval graduation rule for promoting `docs/experiments.json` → `docs/plan.json`.
- Add `proptest` differential & algebraic property test suites in `mneme-core` for (1) DBSP IVM vs full re-evaluation, (2) RBSR reconciliation convergence over random keysets, (3) convergent capability CRDT ACI laws & delegation attenuation, and (4) `bao-tree` / FastCDC / Zstd round-trips and 1-byte bitflip rejection.
- Add Criterion (`[[bench]]`) micro-benchmarks (smoke-verified via `cargo bench --no-run` / `--test` in CI) for Free Join cyclic queries, DBSP IVM delta steps, RBSR diffing, FastCDC/Zstd throughput, and 10k-note commit/snapshot latency.
