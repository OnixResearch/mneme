# Tasks

## Engine (OnixResearch/mneme-core)
- [ ] Implement the pure Charon-subset `check_warrant_conservation` decision function and `EpistemicPosture` ordering in `crates/mneme-kernel`.
- [ ] Implement `audit_epistemic_warrant` in `crates/mneme-memory` integrating `read_set` lineage collapse, calibrated trust discounting, and `RegimeDriftWatch` status.
- [ ] Enforce fail-closed behavior on missing premises, `RegimeDrifted` premises, and posture/belief laundering under both `Downgrade` and `Refuse` policies, while allowing genuine upgrades backed by new in-regime `OracleVerdict`s.
- [ ] Add unit and property tests verifying conservation of posture and belief across all lattice combinations, `RegimeDrifted` caps, and independent oracle upgrades.

## App (OnixResearch/mneme)
- [ ] Pin the updated `mneme-core` revision with `just pin-core <rev>` and verify `just verify-core-pin`.
- [ ] Tag every item emitted by `mneme_compile_context` with canonical posture, belief, and regime-status metadata alongside `context_read_set`.
- [ ] Wire `audit_epistemic_warrant` into agent memory write/promotion paths and implement `mneme agent audit-warrant` (`--candidate`, `--record`, `--policy`, `--json`) in `crates/mneme-cli`.
- [ ] Add end-to-end CLI/MCP tests verifying that an agent attempting to promote a `Proposed` or `RegimeDrifted` premise into an `Accepted` high-belief claim without a new oracle verdict is automatically downgraded or refused.
