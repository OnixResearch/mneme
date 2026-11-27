# Why

While `mneme-kernel` already uses Charon + Aeneas → Lean 4 for 47 pure single-step functions, `mneme-core/scripts/verify-kernel-proofs.mjs:14-16` and `mneme/docs/implementation-coverage.md:943` explicitly note that multi-step concurrent, crash, and distributed interleavings across imperative shells remain unverified:

1. **Unverified multi-step shell protocols:** Commit lock / `FaultPoint::AfterCommit` publication windows (`commit.rs:60-78, 129-163`), retention purge vs cache invalidation & FastCDC chunk GC (`sweep.rs:186-237` — where audit bug `S1` leaked chunks even though `decide_blob` was Lean-verified!), quarantine displace/restore races (`publishing.rs:188-230`), and cross-peer deletion-barrier / revocation monotonicity (`recovery.rs:161-220`, `mneme-sync/src/protocol.rs:732-810`).
2. **Linux-only, non-deterministic network fault tests:** `mneme-sync/tests/patchbay.rs:5-8, 726-770` hardwires concrete `iroh::Endpoint` / `tokio` / Linux namespaces (`nft`/`tc`/`userns`), skipping in Nix/CI, running only 5 scripted scenarios at wall-clock latency, and unable to deterministically interleave storage `FaultPoint` crashes, per-peer clock skew, and retention barriers under one seed.

**Research Basis:** C. Newcombe et al., *How Amazon Web Services Uses Formal Methods* (CACM 58(4), 2015); A. J. J. Davis, M. Hirschhorn, & J. Schvimer, *eXtreme Modelling in Practice* (PVLDB 13(9), 2020 — model-based trace validation); J. Zhou et al., *FoundationDB: A Distributed Unbundled Transactional Key Value Store* (ACM SIGMOD 2021 — Deterministic Simulation Testing).

# What Changes

- Author 3 executable TLA+/Quint protocol specs under `mneme-core/specs/tla/` (`WorkspaceLifecycle.tla`, `RestoreBarrier.tla`, `SyncConvergence.tla`) model-checked with TLC, paired with a `#[cfg(feature = "trace-spec")]` NDJSON state-transition trace hook validated against `TraceSpec.tla` in CI.
- Factor a narrow `trait SyncTransport` out of `SyncNode` (`mneme-sync/src/node.rs:200-265`) and `SyncControlHandler` (`protocol.rs:965-1021`), keeping `IrohTransport` as the thin production impl, and build a single-threaded seeded discrete-event simulator (`mneme-sim`) running ≥500 multi-node fault/crash/clock-skew/retention-barrier histories in `< 30s` on any OS with bit-exact `MNEME_DST_SEED=<u64>` replay.
