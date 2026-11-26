# Design: Executable TLA+/Quint Protocol Specs, Trace Validation, & FoundationDB-Style DST

## 1. TLA+/Quint Protocol Specs & Trace Validation (`mneme-core/specs/tla/`)
- **`WorkspaceLifecycle.tla`:** Models CAS commits (`shared_commit_lock` vs `exclusive_sweep_lock`), `eligibility_generation` barriers, `FaultPoint` crashes, quarantine publication, and retention purge + chunk GC.
- **`RestoreBarrier.tla`:** Models backup/restore markers and suppression ledger monotonicity.
- **`SyncConvergence.tla`:** Models multi-peer RBSR + signed `PushHead` + `RevocationSet` G-Set + capability expiry + `CalmSeal`.
- **Automated Trace Validation (`#[cfg(feature = "trace-spec")]`):** Emit compact NDJSON state-transition events from `mneme-store` and `mneme-sync` tests and check them directly against `TraceSpec.tla` via TLC in CI so any shell behavior diverging from the formal protocol fails the build.

## 2. Single-Threaded Deterministic Simulation Testing (`mneme-sim`)
- Factor `trait SyncTransport` (control request/response, blob fetch/put, gossip broadcast/recv) + `SimClock` / `SimScheduler` out of `SyncNode` (`node.rs:200-265`) and `SyncControlHandler::resolve_request` (`protocol.rs:1010`).
- Build dev-only `mneme-sim` using a single-threaded `BinaryHeap<(SimTime, EventId, Event)>` driven by one `u64` seed (`MNEME_DST_SEED`) over $N \in [2, 5]$ simulated `SyncNode`s + `Workspace`s, injecting deterministic packet drop/reorder/duplicate/asymmetric-partition, per-peer clock skew ($\pm \Delta t$), randomized `FaultPoint` crashes (`injectors.rs:6-21`) with restart/recovery, and retention barrier advances.
- Assert global invariants at every quiescence window: RBSR/head convergence, zero resurrection of forgotten records, zero cross-scope blob/head leakage, and immediate revoked-capability rejection after `RevocationSet` merge.

## Verification Plan
- TLC checks all 3 specs exhaustively up to bounded depth with zero safety/liveness counterexamples, and re-introducing `S1` (unpurged chunk after `Purged`) or dropped `eligibility_generation` pinning is caught by both TLC and `TraceSpec` trace validation.
- `cargo test -p mneme-sync --test dst` runs ≥500 seeded multi-node histories in `< 30s` cross-platform (no `nft`/`tc`/`userns`) with bit-exact replay via `MNEME_DST_SEED`.
