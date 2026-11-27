# Tasks

## Phase 1 — `mneme-prolog` SLG Tabling & `QueryMode::Abduce`
- [x] Add recursive SCC detection and automatic `:- table p/n.` (or bounded pure-Rust SLG engine metered by `mneme_kernel::budget::charge`) in `mneme-core/crates/mneme-prolog`.
- [x] Implement `QueryMode::Abduce { abducibles, max_assumptions }` with `s(CASP)`-style dual-rule guarded negation (gated by `absence_established`) and `denial` consistency checks surfacing only `Proposed` `PlanProposal`s.

## Phase 2 — Counterfactual Provenance INet Benchmark & Pre-Registered Kill Gate (`#5`)
- [x] Implement in-process bounded-arena Interaction Combinator counterfactual provenance evaluator + memoized Rust DAG baseline in `mneme/crates/mneme-eval/src/inet/`.
- [x] Run 1,000-schedule Lafont confluence tests and the 500-node $\times$ $K \in \{16, 64, 256\}$ pre-registered $\ge 2\times$ speedup benchmark gate, documenting the go/no-go decision in `docs/benchmarks.md`.

## Phase 3 — Verification
- [x] Verify cyclic `reach` `< 50 ms` parity, minimal consistent abduction tests, and all core & app gates pass.
