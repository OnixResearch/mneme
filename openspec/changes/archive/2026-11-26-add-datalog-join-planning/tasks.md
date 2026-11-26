# Tasks: add-datalog-join-planning

## 1. Indexed joins, greedy planner, and equivalence verification

- [x] 1.1 Implement deterministic `FactColumnIndex` on `FactStore`, greedy body ordering (`plan_rule_body`), early bound `Compare`/`Negative` pushdown, indexed joins, and `O(log N)` ground-negation probes in `mneme-core` `crates/mneme-datalog/src/engine.rs`, preserving identical rows, row order, `supports` order/truncation, coverage, and bounded work accounting (`OnixResearch/mneme-core#15`, commit `ed0f382`).
- [x] 1.2 Verify regression on the unfactored 5-atom entity/relation bridge query (194 records), cyclic triangles, body permutations, seeded property equivalence vs the naive written-order evaluator, and full `mneme-core` workspace gates (`just rust-check` and `just octet`: 0 findings).
- [x] 1.3 Bump the `mneme` workspace pin (`Cargo.toml`, `Cargo.lock`, `flake.nix`, `flake.lock`) to the merged `mneme-core` `main` commit after `OnixResearch/mneme-core#15` lands, and run `just planning`, `just rust-lint`, `just rust-test`, `just proofs`, and `just acceptance` in `mneme`.
