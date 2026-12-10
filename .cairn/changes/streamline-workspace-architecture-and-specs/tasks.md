# Tasks

## Engine Decomposition & Octet Ratchet (`OnixResearch/mneme-core`)
- [ ] Decompose `mneme-datalog/src/engine.rs`, `mneme-store/src/coordinator/mod.rs`, `mneme-memory/src/service.rs`, and `mneme-api/src/service.rs` into `<= 1,500`-LoC focused submodules with zero public API changes.
- [ ] Burn down `mneme-core` `octet-baseline/` accepted findings by `>= 50%` and verify `just check` + `just proofs`.

## App Decomposition, Spec Consolidation, & Doc Freshness (`OnixResearch/mneme`)
- [ ] Decompose `crates/mneme-desktop/src/shell/desktop.rs`, `views.rs`, and `crates/mneme-cli/src/codecmd.rs` into `<= 1,500`-LoC focused submodules and add `.cairn/claim-units.ncl` mapping narrow Kiln claim units.
- [ ] Add `scripts/sync-status-docs.mjs --check` wired into `npm run check:docs` to auto-verify `README.md` status/latency blocks against canonical `gate.json` and `docs/plan.json`.
- [ ] Prune permanently closed `NO-GO` experimental runtime code (preserving archived verdict docs/receipts) and ratchet `octet-baseline.json` down by `>= 50%`.
- [ ] Add a max-LoC ratchet check for new production `.rs` files in `scripts/check-repo-policy.mjs` and pass `just check` + `just rust-test` + `just acceptance`.
