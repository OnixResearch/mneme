# Tasks

## Phase 1 — TLA+/Quint Protocol Specs & Trace Validation
- [x] Author `WorkspaceLifecycle.tla`, `RestoreBarrier.tla`, and `SyncConvergence.tla` under `mneme-core/specs/tla/` and verify bounded TLC safety/liveness properties.
- [x] Add `#[cfg(feature = "trace-spec")]` NDJSON transition hooks in `mneme-store` and `mneme-sync` and wire TLC `TraceSpec.tla` validation into CI.

## Phase 2 — FoundationDB-Style Deterministic Simulation (`mneme-sim`)
- [x] Extract narrow `trait SyncTransport` out of `SyncNode` (`node.rs:200-265`) and `SyncControlHandler` (`protocol.rs:965-1021`), preserving `IrohTransport` as the production implementation.
- [x] Implement single-threaded seeded discrete-event simulator (`mneme-sim`) interleaving network faults, per-peer clock skew, storage `FaultPoint` crashes/restarts, and retention barriers under `MNEME_DST_SEED`.

## Phase 3 — Verification
- [x] Verify ≥500 seeded multi-node DST histories pass in `< 30s`, verify fault-seeded regressions (`S1`, stale-seq rollback, dropped `RevocationSet` merge) are deterministically caught and replayed, and pass all core & app gates.
