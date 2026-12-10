# Tasks

## Engine (`OnixResearch/mneme-core`)
- [ ] Implement dense `u32` `SymbolTable` and compact `ProvenanceArena` in `crates/mneme-datalog` with canonical sort-order preservation and `#![forbid(unsafe_code)]`.
- [ ] Replace `BTreeMap<FactKey, FactData>` and `FactColumnIndex` inside `mneme-datalog` semi-naive and Free Join evaluators with contiguous sorted `[u32; K]` / CSR relation storage.
- [ ] Implement deterministic adornment + magic-sets demand rewriting for bound recursive queries (including `blast_radius(target, ?Caller)`), preserving stratified negation and completeness semantics.
- [ ] Implement persistent, BLAKE3-verified, revision-stamped standing-view checkpoints with DBSP delta advance and fail-closed invalidation on `eligibility_generation` advance.
- [ ] Add differential property tests (proptest) proving bit-for-bit parity between legacy reference evaluation and columnar + magic-sets + standing-view evaluation across epistemic semiring, WFS negation, Why-Not, and erasure barriers.

## App (`OnixResearch/mneme`)
- [ ] Pin updated `mneme-core` with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Pass bound query arguments from `mneme memory query`, `mneme_blast_radius`, `mneme_query_datalog`, and `mneme_datalog_repl` into the demand-driven evaluator.
- [ ] Add automated 135k-record repository-scale Datalog gate in `crates/mneme-eval` asserting `blast_radius <= 3.0 s`, peak RSS `<= 256 MiB`, `0` parity drift vs BFS, and default-budget (`<= 2,000 ms`) completion for single-symbol `blast_radius` and the 4 non-`blast_radius` predicates.
- [ ] Record before/after measurements in `docs/benchmarks.md` and pass `just check` + `just rust-test` + Octet gate.
