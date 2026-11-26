# Design: Standardize OpenSpec/Cairn Hygiene, 5-File Core Pinning, & 3-Tier Sharded Octet Ratchet

## 1. OpenSpec & Documentation Hygiene
- Archive the 6 100%-checked changes (`add-datalog-free-join`, `add-datalog-mcp-repl`, `add-dbsp-datalog-ivm`, `add-identifier-ingest`, `add-miner-contract`, `add-batch-import-and-streaming-blobs`) into `openspec/changes/archive/` with baseline specs under `openspec/specs/`.
- Check off task `1.3` on `add-datalog-join-planning` and `add-datalog-provenance-semiring` (already pinned to `mneme-core@f3b2653`) and archive both.
- Sync `acceptance/required-capabilities.json` with `docs/plan.json` (76 product capabilities) so `node scripts/loop-state.mjs verify` exits 0.
- Update `mneme/AGENTS.md`, `mneme/README.md`, `mneme-core/README.md`, `mneme-core/justfile`, and `docs/implementation-state.json` to reflect 12 backend crates (`mneme-sync` included), 93 changes, and `mneme-tablet`, and author `mneme-core/AGENTS.md` (documenting kernel rules, `octet-all`, and `just rust-check`).
- Extend `scripts/check-docs.mjs` to warn/fail when an `in_progress` change has 100% tasks checked `[x]` without archival and reconcile Cairn vs OpenSpec boundary documentation cleanly.

## 2. One-Command 5-File Core Pinning (`just pin-core <rev>`)
- Create `mneme/scripts/pin-core.mjs <rev>` to deterministically update:
  1. `Cargo.toml` (all 12 `mneme-*` git pins)
  2. `Cargo.lock` (`cargo update -p mneme-core ...`)
  3. `crates/mneme-android/Cargo.lock`
  4. `flake.nix` (`mneme-core` input rev)
  5. `flake.lock` (`nix flake lock --update-input mneme-core`)
- Extend `mneme/scripts/verify-core-dependency.mjs` to validate **all 5 files** match the exact same commit SHA, and switch `CORE_REPO_URL` from `ssh://git@github.com/OnixResearch/mneme-core.git` to `https://github.com/OnixResearch/mneme-core.git` (eliminating the fragile CI SSH→HTTPS gitconfig rewrite).

## 3. 3-Tier Sharded Octet Ratchet
- **Tier 1 (PR-blocking `deny`, zero baseline):** Safety/correctness rules in `dylint.toml` plus `core_source_scopes = ["crates/mneme-kernel/src/", "crates/mneme-core/src/", "crates/mneme-datalog/src/", "crates/mneme-memory/src/"]` in `mneme-core/dylint.toml`. Remove dead `renamed_imports` / `underscore_in_module_filename` keys.
- **Tier 2 (per-crate monotonic ratchet):** Replace monolithic `octet-baseline.json` with `octet-baseline/<crate>.json` (eliminating parallel-swarm merge conflicts) and add a CI check asserting `new_count <= base_count` per crate (forbidding silent baseline expansion).
- **Tier 3 (advisory):** Move high-noise heuristic lints (`assertion_density` — 53% of entries — `ambiguous_params`, `numeric_units`) into an opt-in advisory report (`just octet-advisory`) rather than blocking the ratchet.

## Verification Plan
- `node scripts/loop-state.mjs verify` exits 0.
- `node scripts/verify-core-dependency.mjs` validates all 5 files and rejects a deliberately drifted `crates/mneme-android/Cargo.lock` or `flake.nix`.
- `just check` and per-crate sharded `octet-all` pass in both `mneme-core` and `mneme`.
