# Design: Close `mneme-eval`, `proptest` Differential, & Criterion Benchmark Blind Spots

## 1. `mneme-eval` Acceptance Coverage & Graduation Policy
- Author deterministic offline fixture suites in `fixtures/evaluation/` and register them in `fixtures/evaluation/manifest.json` covering:
  - **Storage & integrity:** BLAKE3 default + legacy SHA-256 compat, `bao-tree` verified spans, Zstd/FastCDC dedup & erasure, `workspace verify`, SQLite metadata projection, batch import & streaming blobs.
  - **Reasoning & provenance:** Free Join cyclic queries, epistemic semiring non-promotion & Why-Not `explain-missing`, DBSP IVM `ReplSession::advance`, multi-vault `--attach` + `irpc` federation, ATMS `oracle-verdicts`, inline `[mneme-query]`.
  - **Sync, code, & ingest:** Iroh P2P sync + RBSR + `concap` revocation, `code index` + incremental `git diff` + `vein`/oracle ingest, `ingest` (arXiv/DOI) + `pages convert` (`derived` provenance), `miner run`, Global-Workspace budgets, Cluster Graph Explorer bounds.
- Document and enforce in `check-docs.mjs` that any `experiments.json` capability graduating to `docs/plan.json` must have ≥1 registered `mneme-eval` suite.

## 2. `proptest` Differential & Algebraic Invariant Suites (`mneme-core`)
- Add `proptest` as a dev-dependency in `mneme-core` with deterministic seeds / regression files for 4 high-risk engines:
  1. **`mneme-datalog` DBSP IVM:** random sequences of inserts, replacements, tombstones, stratified negation, and recursive rules asserting `advance_to_revision` == fresh `Service::build` on rows, `supports`, `epistemic`, and `coverage`.
  2. **`mneme-sync` RBSR:** random sorted keysets `(A, B)` of varying sizes & symmetric differences asserting exact missing-set convergence, round count $O(\Delta \log N)$, and malformed-frame rejection.
  3. **`mneme-sync` Convergent Capabilities (`concap`):** random delegation graphs & tombstone merges asserting ACI semilattice laws (commutativity, associativity, idempotence), non-escalation, and revocation dominance.
  4. **`mneme-store` Content Objects (`outboard.rs` + `dedup.rs` + `payload.rs`):** random payloads across size boundaries (0 B, 16 KiB, 64 KiB, 256 KiB) + random 1-byte bitflips asserting exact round-trip and 100% corruption detection across raw BLAKE3, `.obao4`, Zstd, Zstd-dict, and FastCDC.
  5. **`mneme-core` Preserves Wire Conformance (`binary.rs` + `transport.rs`):** vendor the official Apache-2.0 conformance test suite (`gitlab.com/preserves/preserves/tests/samples.bin`, pinned with upstream commit SHA + license notice) into `crates/mneme-core/tests/fixtures/` and verify every Mneme-profile-admissible vector (respecting `MAX_DEPTH`, `MAX_INTEGER_BYTES`, annotation stripping, and no-Float32 profile rules) round-trips canonically through `mneme_core::binary` and `mneme_core::transport`, while strictly rejecting every upstream invalid/non-canonical vector (`decode_error`, `decode_eof`, `non_canonical`). Keeps `mneme-core`'s `#![forbid(unsafe_code)]` minimal runtime dependency set untouched (zero runtime dependency on pre-release `preserves-rs`).

## 3. Criterion Micro-Benchmark Suite (`[[bench]]`)
- Add `criterion` dev-dependency and `[[bench]]` targets in `mneme-core` (`mneme-datalog`, `mneme-store`, `mneme-sync`) and `mneme` (`mneme-eval`) covering:
  - Free Join cyclic triangle / 4-clique & 5-atom bridge work/latency.
  - DBSP IVM single-commit delta vs full rebuild latency.
  - RBSR reconciliation bandwidth & latency on 10k-key vaults with Δ = 5.
  - FastCDC + Zstd-dict compression ratio & verify throughput.
  - 10k-note save & metadata-projection lookup latency.
- Run `cargo test --benches` in CI so benchmark targets never bit-rot.

## Verification Plan
- `mneme-cli eval run` passes all new `fixtures/evaluation/` suites deterministically offline.
- `cargo test --locked --workspace` runs all 4 `proptest` suites cleanly (with bounded `PROPTEST_CASES` for fast CI and higher counts locally).
- `cargo test --locked --workspace --benches` compiles and smoke-passes all Criterion benchmarks.
