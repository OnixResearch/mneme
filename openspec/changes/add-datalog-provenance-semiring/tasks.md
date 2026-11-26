# Tasks: add-datalog-provenance-semiring

## 1. Epistemic provenance semiring and Why-Not provenance

- [x] 1.1 Implement `EpistemicStatus` (`Accepted > Proposed > Rejected`) semiring propagation and iterative bounded `explain_missing` Why-Not provenance in `mneme-core` `crates/mneme-datalog` (`src/provenance.rs`, `src/lib.rs`, `src/engine.rs`), update `mneme-api` and `mneme-prolog`, and verify semiring laws and ATMS verdict Why-Not tests.
- [x] 1.2 Wire `mneme memory explain-missing` and `epistemic` query output in `mneme-cli` (`src/main.rs`, `src/memorycmd.rs`, `src/datalogcmd.rs`), add CLI integration tests on an ATMS verdict fixture, and sync all 5 core pin files to the stacked `mneme-core` branch.
- [ ] 1.3 Re-pin `mneme` (`Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`) to the merged `mneme-core` `main` commit once the core PR lands, and re-run `just check` and `NIX_CONFIG="builders =" node scripts/verify-core-dependency.mjs checks`.
