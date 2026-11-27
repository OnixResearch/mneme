# Tasks

## Phase 1 — Heterogeneous PPR (`mneme-recall`)
- [x] Implement `mneme-core/crates/mneme-recall/src/ppr.rs` (`Mode::GraphPpr`, degree-normalized seeding, bounded deterministic power iteration / ACL push, direct projection onto citable `assertion`/`source` candidates, zero `proposed`/`rejected` leakage).
- [x] Verify citable evidence $\ge 0.65$ at `(8, 4096)` on `entity_seeded_comparison.rs` plus hub-dilution and 0-ULP erasure-confinement tests.

## Phase 2 — Conformal Risk Control (`mneme-eval` & `mneme-recall`)
- [x] Implement offline CRC calibrator (`mneme-eval/src/benchmark/conformal.rs`) emitting content-addressed `CalibrationProfile`s over pre-RRF scores.
- [x] Wire opt-in `calibration` threshold filtering into `mneme-recall::Request` (`"below-conformal-threshold"` omissions, `absence_established == false`) and `abstention_signal` into `WorkspaceBundle`, enabling LongMemEval_S `_abs` evaluation.

## Phase 3 — Snapshot-Pure ACT-R/FSRS Salience (`globalworkspace`)
- [x] Implement opt-in `RankingPolicy::SalienceActR` in `mneme/crates/mneme-cli/src/globalworkspace/query.rs` using ancestry-root-deduplicated committed timestamps $\le t_{\text{at}}$ and expose `salience_activation` + `independent_event_count`.
- [x] Verify all core & app gates, CRC 100-split risk bounds, and priming nDCG@5 tests pass.
