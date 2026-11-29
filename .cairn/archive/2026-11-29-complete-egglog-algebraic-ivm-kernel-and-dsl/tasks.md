# Tasks

## Phase 1 — Lean 4 E-Graph Kernel Proofs (`mneme-core`)
- [x] Add `mneme_kernel::egraph` (`crates/mneme-kernel/src/egraph.rs`) covering deterministic canonical selection, two-tier epistemic non-promotion (`Accepted × Proposed = Proposed`), stratum admission, monotone lattice joins, and strict extraction cost ordering.
- [x] Add `proofs/kernel/MnemeKernelProofs/EGraph.lean`, regenerate `MnemeKernel.lean` & `inventory.json`, and verify `just proofs` passes with 0 `sorry`s, standard axioms only, and full kernel replay.

## Phase 2 — Algebraic Egglog & Incremental IVM (`mneme-core`)
- [x] Extend `mneme-datalog` with `TermExpr`, `Action::Make`, `Action::UnionExpr`, hashconsed Skolem e-classes, e-node congruence closure, and epistemic-stratified cycle-safe cost-based extraction (`CostModel`, `AstSizeCost`, `WeightedCost`), delegating kernel invariants to `mneme_kernel::egraph`.
- [x] Implement incremental e-graph maintenance in `ReplSession` / `ivm` (preserving live `Build::eclasses`, monotone incremental union/rebuild fast path, exact scoped recomputation on retraction, differential parity tests vs fresh `Service::build`).
- [x] Verify `just proofs`, `just rust-check`, `cargo test --benches`, Tier 1 `just octet`, monotonic Tier 2 `octet-sharded.mjs`, and Nix checks on `mneme-core`, and push `main`.

## Phase 3 — `.mneme` DSL, CLI, MCP, & Skill (`mneme`)
- [x] Pin `mneme-core` across all 5 pin files (`just pin-core` & `just verify-core-pin`).
- [x] Expose `union`, `make`, nested constructors, `merge(max|min|set-union, ...)`, and `extract` in `.mneme` / `[mneme]` DSL + `mneme check`.
- [x] Expose `actions`/`lattice_merge` in CLI JSON bundles, add `mneme memory eclasses` & `mneme memory extract`, add `eclasses`/`extract` actions to `mneme_datalog_repl` MCP tool, and update `skills/mneme/SKILL.md`.
- [x] Add end-to-end DSL, CLI, and MCP tests, verify `just check`, `cargo-octet`, full Rust test suites, and Nix sandbox checks, archive this Cairn, and push `main`.
