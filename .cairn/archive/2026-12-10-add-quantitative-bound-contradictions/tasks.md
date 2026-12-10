# Tasks

## Engine (OnixResearch/mneme-core)
- [x] Define `ScaledValue` (exact `i128` fixed-point rational with overflow-safe comparison), `BoundRelation`, and `MetricBound` (with canonical `unit` and optional `ValidityEnvelope`) in `crates/mneme-memory`.
- [x] Implement exact interval intersection and point-membership checks handling strict (`<`, `>`) vs inclusive (`<=`, `>=`) endpoints and lossless unit-family normalization.
- [x] Implement the deterministic contradiction & ASPIC+ attack synthesizer comparing `MetricBound` assertions against `OracleVerdict` observations and pairwise incompatible bounds, respecting `ValidityEnvelope` compatibility.
- [x] Add unit and property tests covering boundary equality (`< 5` vs `>= 5` vs `<= 5`), scale alignment, disjoint regime non-contradiction, overflow safety, and ASPIC+ attack generation.

## App (OnixResearch/mneme)
- [x] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [x] Wire `mneme memory check-bounds` (`--scope`, `--metric`, `--json`) in `crates/mneme-cli` and expose `MetricBound` authoring flags/JSON payloads.
- [x] Surface synthesized bound contradictions and ASPIC+ attacks in belief/conflict inspection commands.
- [x] Add end-to-end CLI integration tests exercising `OracleVerdict` bound falsification, pairwise incompatible bounds, and disjoint-regime non-contradiction.
