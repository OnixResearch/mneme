# Tasks

## Engine (OnixResearch/mneme-core)
- [ ] Implement exact `i128` fixed-point Brier score and deterministic clamped log-loss accumulators in `crates/mneme-memory` (with pure arithmetic helpers in `crates/mneme-kernel`).
- [ ] Build the per-producer calibration ledger aggregating `OracleVerdict` and `Retracted`/`Superseded` outcomes weighted by `read_set` independence (`N_eff`).
- [ ] Implement Subjective Logic trust discounting (`trust_discount` / `⊗`) with exact simplex preservation (rounding remainder to uncertainty `u`), non-amplification, and monotonicity invariants.
- [ ] Add unit and property tests verifying simplex invariants, monotonicity, zero-trust vacuity, and deterministic fixed-point Brier/log-loss scoring across outcome sequences.

## App (OnixResearch/mneme)
- [ ] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Wire `mneme memory calibration` in `crates/mneme-cli` supporting `--producer`, `--scope`, and `--json` output.
- [ ] Integrate calibrated trust discounting into belief evaluation/inspection commands and surface pre-discount vs post-discount opinions.
- [ ] Add end-to-end CLI integration tests verifying that an overconfident producer with refuted verdicts has its subsequent assertions automatically discounted relative to a calibrated oracle.
