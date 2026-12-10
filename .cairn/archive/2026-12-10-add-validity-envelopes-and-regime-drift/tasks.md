# Tasks

## Engine (OnixResearch/mneme-core)
- [x] Define `ValidityEnvelope`, `RegimePredicate` (`Eq`, `Neq`, `Lte`, `Gte`, `InSet`, `MatchesDigest`), `RegimeValue`, and pure deterministic evaluation (`Satisfied` / `UnknownMissingFact` / `RegimeDrifted`) in `crates/mneme-memory` (with kernel predicate helper in `crates/mneme-kernel`).
- [x] Attach optional `validity_envelope` metadata to assertions and `OracleVerdict` records with backward-compatible serde defaults.
- [x] Implement the $O(\Delta)$ DBSP `RegimeDriftWatch` with inverted key indexing in `crates/mneme-datalog` / `crates/mneme-memory` and differential parity tests against full-snapshot evaluation.
- [x] Add unit and property tests covering all 6 predicate variants, missing-fact handling, drift detection on world-state updates, drift clearing on rollback/restoration, and $O(\Delta)$ incremental step complexity.

## App (OnixResearch/mneme)
- [x] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [x] Expose `--validity-envelope` on assertion/verdict authoring paths and world-state fact binding commands in `crates/mneme-cli`.
- [x] Implement `mneme memory regime-status` (`--scope`, `--drifted-only`, `--json`) reporting live world-state facts and `RegimeDrifted` assertions/verdicts.
- [x] Add end-to-end CLI tests verifying that updating a world-state fact immediately surfaces `RegimeDrifted` assertions with exact predicate violation details.
