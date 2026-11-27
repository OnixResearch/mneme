# Tasks

## Phase 1 — Epistemic-Stratified E-Graph Engine (`mneme-datalog`)
- [x] Implement deterministic `UnionFind` (smallest `RecordId` canonical rep), two-tier (`Accepted` vs `Proposed` overlay) `EClassTable`, and metered `rebuild` congruence closure in `mneme-core/crates/mneme-datalog/src/egraph.rs`.
- [x] Add `Action::Union { left, right }` + lattice merge head validation in `rules.rs` and integrate `FactTrie` recanonicalization with `freejoin.rs` and `Budget::charge`.

## Phase 2 — Verification & Benchmarks
- [x] Add regression tests covering 1,000-entity / 50-cluster federated alias + `ast_clone_of` saturation ($\ge 20\times$ work/row reduction vs transitive `same_as`), insertion-order invariance, and `Accepted × Proposed = Proposed` non-promotion.
- [x] Re-pin `mneme` across all 5 pin files and verify `just rust-check`, `octet-all`, and `just check` pass.
