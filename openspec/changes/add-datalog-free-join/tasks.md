# Tasks: add-datalog-free-join

## 1. Free Join sorted-trie evaluator and equivalence verification

- [x] 1.1 Implement deterministic `FactTrie` (`BTreeMap<Value, TrieNode>`) on `FactStore` with incremental `add_fact` maintenance, `select_variable_order`, early `Compare` and ground `Negative` pushdown, and iterative minimum-cardinality multi-way intersection in `mneme-core` (`crates/mneme-datalog/src/freejoin.rs`, commit `fbad335`), preserving exact rows, row order, `supports` provenance order/truncation, coverage, and bounded work accounting.
- [x] 1.2 Add cyclic triangle hub, cyclic 4-clique hub, and 40-case seeded cyclic property equivalence tests against both binary indexed join (`#98`) and naive written-order evaluation, plus end-to-end integration tests in `crates/mneme-datalog/tests/datalog.rs`, and pass all `mneme-core` gates (`just rust-format-check`, `just rust-check`, `just octet`, and `nix build --option builders "" ".#checks.x86_64-linux.octet-all" --no-link`).
- [x] 1.3 Sync `mneme` workspace pins (`Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`), record before/after benchmark numbers in `docs/datalog-evaluation.md`, and pass `just check` and `NIX_CONFIG="builders =" node scripts/verify-core-dependency.mjs checks`.
