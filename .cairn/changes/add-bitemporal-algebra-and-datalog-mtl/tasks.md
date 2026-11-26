# Tasks

## Phase 1 — `mneme_kernel::temporal` & Lean 4 Proofs
- [ ] Implement `mneme_kernel::temporal` (`Period([start, end))`, `IntervalSet`, `intersect`, `coalesce`, Allen predicates, bounded DatalogMTL operators, fail-closed `Unknown`).
- [ ] Prove associativity, empty annihilation, coalescing snapshot-equivalence, and fail-closed `Unknown` in `mneme-core/proofs/kernel/` (zero `sorry`s; update proof ledger via `verify-kernel-proofs.mjs --update`).

## Phase 2 — Half-Open Expiry, Sequenced Datalog Joins, & DatalogMTL
- [ ] Migrate `ValidTime` / `valid_time_applies` (`beliefs.rs:895-902`) and `plan_expiry` (`mneme-retention/src/lib.rs:1236-1239`) to half-open `[start, end)` with legacy `Instant` compatibility.
- [ ] Replace `temporal_parameters: BTreeSet<String>` in `mneme-datalog/src/engine.rs` with coalesced `IntervalSet` sequenced joins (pruning disjoint overlaps when `at == None`) and add bounded DatalogMTL literals (`diamond_minus`, `box_minus`, `since`) with `max_intervals_per_fact` + `Budget::charge`.
- [ ] Add `View::bitemporal_diff(rev_a, rev_b, valid_window)` in `mneme-memory`.

## Phase 3 — Verification & App Integration
- [ ] Add regression tests for expiry handoff, disjoint-interval pruning, coalescing invariance, and 100-trace discrete-oracle parity on `retested_within_24h` / `sustained_verified_7d`.
- [ ] Re-pin `mneme` across all 5 pin files and verify `just proofs`, `just rust-check`, `octet-all`, and `just check` pass.
