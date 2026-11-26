# Tasks

## Phase 1 — `mneme-eval` Acceptance Suites (`mneme`)
- [ ] Add deterministic offline evaluation suites in `fixtures/evaluation/` + `manifest.json` covering newly merged storage/crypto, reasoning/IVM/semiring, P2P sync/RBSR/concap, code-indexing, ingest/pages-convert, miner, Global-Workspace, and cluster-graph capabilities.
- [ ] Add an eval-graduation check in `scripts/check-docs.mjs` requiring ≥1 `mneme-eval` suite when promoting a capability from `docs/experiments.json` to `docs/plan.json`.

## Phase 2 — `proptest` Differential Suites (`mneme-core`)
- [ ] Add `proptest` differential suite for DBSP IVM (`advance_to_revision` == fresh `Service::build`) in `crates/mneme-datalog`.
- [ ] Add `proptest` suites for RBSR set reconciliation convergence and `concap` ACI/delegation-attenuation laws in `crates/mneme-sync`.
- [ ] Add `proptest` round-trip & 1-byte bitflip rejection suite for `outboard.rs` (`bao-tree`), `dedup.rs` (FastCDC + Zstd dicts), and `payload.rs` in `crates/mneme-store`.
- [ ] Vendor official `gitlab.com/preserves/preserves/tests/samples.bin` (with pinned commit SHA & Apache-2.0 notice) into `crates/mneme-core/tests/` and add a wire-conformance oracle verifying canonical round-trip + invalid/non-canonical rejection in `mneme_core::{binary, transport}` without adding `preserves-rs` as a runtime dependency.

## Phase 3 — Criterion Micro-Benchmarks & CI Smoke Gate
- [ ] Add `[[bench]]` Criterion targets for Free Join, DBSP IVM, RBSR diffing, FastCDC/Zstd, and 10k-note save/metadata lookup.
- [ ] Wire `cargo test --benches` into CI and verify all `mneme-core` and `mneme` gates pass.
