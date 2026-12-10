# Tasks

## Engine (OnixResearch/mneme-core)
- [x] Implement `ViewRef` snapshot extraction and lineage-aware symmetric evidence delta `(E_A \ E_B, E_B \ E_A)` in `crates/mneme-memory`.
- [x] Implement pooled ASPIC+ re-evaluation with calibrated trust discounting and regime-compatibility checking.
- [x] Implement the 3-way dispute classifier (`InformationalResolvable`, `AxiomaticIrreducible`, `RegimeDivergent`, plus `Agreed`) with decisive-evidence and conflicting-axiom witness extraction.
- [x] Add unit tests covering all three disagreement classes, echo-chamber delta deduplication, and determinism across view-order swaps `(V_A, V_B)` vs `(V_B, V_A)`.

## App (OnixResearch/mneme)
- [x] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [x] Implement `mneme memory decompose-disagreement` (`--view-a`, `--view-b`, `--claim`, `--json`) in `crates/mneme-cli`.
- [x] Expose disagreement decomposition in `mneme-mcp` for multi-agent conflict resolution workflows.
- [x] Add end-to-end CLI integration tests exercising `InformationalResolvable`, `AxiomaticIrreducible`, and `RegimeDivergent` across two scopes/revisions.
