# Tasks

## Phase 1 — OpenSpec, Planning, & Docs Cleanup (`mneme` & `mneme-core`)
- [x] Archive the 6 completed OpenSpec changes (`add-datalog-free-join`, `add-datalog-mcp-repl`, `add-dbsp-datalog-ivm`, `add-identifier-ingest`, `add-miner-contract`, `add-batch-import-and-streaming-blobs`) and resolve/archive the 2 stale re-pin changes (`add-datalog-join-planning`, `add-datalog-provenance-semiring`).
- [x] Sync `acceptance/required-capabilities.json` with `docs/plan.json` so `node scripts/loop-state.mjs verify` exits 0, and add a `check-docs.mjs` guard flagging 100%-checked unarchived changes.
- [x] Update stale crate/change counts in `mneme/AGENTS.md`, `mneme/README.md`, `mneme-core/README.md`, `mneme-core/justfile`, and `docs/implementation-state.json`, and author `mneme-core/AGENTS.md`.

## Phase 2 — One-Command 5-File Core Pinning
- [x] Add `mneme/scripts/pin-core.mjs <rev>` and `just pin-core <rev>` to atomically update `Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, and `flake.lock`.
- [x] Extend `mneme/scripts/verify-core-dependency.mjs` to validate all 5 pin files (adding unit tests in `test-core-dependency.mjs` for Android lockfile & `flake.nix` drift) and migrate `CORE_REPO_URL` to public HTTPS.

## Phase 3 — 3-Tier Sharded Octet Ratchet
- [x] Add `core_source_scopes` to `mneme-core/dylint.toml` and remove dead `renamed_imports` / `underscore_in_module_filename` entries from both repos.
- [x] Shard `octet-baseline.json` into per-crate `octet-baseline/<crate>.json` files, move Tier 3 noisy heuristic lints (`assertion_density`, `ambiguous_params`, `numeric_units`) to `just octet-advisory`, and enforce monotonic per-crate counts in CI.
- [x] Verify `just check`, `loop-state.mjs verify`, and `octet-all` pass cleanly in both repos.
