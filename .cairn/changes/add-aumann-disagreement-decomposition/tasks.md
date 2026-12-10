# Tasks

## Engine (OnixResearch/mneme-core)
- [ ] Implement `ViewRef` snapshot extraction and lineage-aware symmetric evidence delta `(E_A \ E_B, E_B \ E_A)` in `crates/mneme-memory`.
- [ ] Implement pooled ASPIC+ re-evaluation with calibrated trust discounting and regime-compatibility checking.
- [ ] Implement the 3-way dispute classifier (`InformationalResolvable`, `AxiomaticIrreducible`, `RegimeDivergent`, plus `Agreed`) with decisive-evidence and conflicting-axiom witness extraction.
- [ ] Add unit tests covering all three disagreement classes, echo-chamber delta deduplication, and determinism across view-order swaps `(V_A, V_B)` vs `(V_B, V_A)`.

## App (OnixResearch/mneme)
- [ ] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Implement `mneme memory decompose-disagreement` (`--view-a`, `--view-b`, `--claim`, `--json`) in `crates/mneme-cli`.
- [ ] Expose disagreement decomposition in `mneme-mcp` for multi-agent conflict resolution workflows.
- [ ] Add end-to-end CLI integration tests exercising `InformationalResolvable`, `AxiomaticIrreducible`, and `RegimeDivergent` across two scopes/revisions.
