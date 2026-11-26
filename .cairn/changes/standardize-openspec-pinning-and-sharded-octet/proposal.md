# Why

Post-merge methodology audit of `mneme@73a3e41` and `mneme-core@f3b2653` identified severe OpenSpec, core-pinning, and Octet-ratchet drift accumulated across 48 rapid PRs (`audit-methodology` A3, A4, A5, C2, C3, C4):

1. **OpenSpec & Planning Drift:**
   - **6 active changes with 100% tasks checked `[x]`** were left unarchived (`add-datalog-free-join`, `add-datalog-mcp-repl`, `add-dbsp-datalog-ivm`, `add-identifier-ingest`, `add-miner-contract`, `add-batch-import-and-streaming-blobs`).
   - **2 active changes** (`add-datalog-join-planning`, `add-datalog-provenance-semiring`) remain open only on stale `"re-pin after core PR merges"` tasks despite `mneme@73a3e41` already pinning merged `mneme-core@f3b2653`.
   - `acceptance/required-capabilities.json` (72 entries) is out of sync with `docs/plan.json` (76 product capabilities), causing `scripts/loop-state.mjs verify` to fail at `completionAudit()` (`loop-state.mjs:357-360`).
   - Top-level docs (`mneme/AGENTS.md`, `mneme/README.md`, `mneme-core/README.md`, `mneme-core/justfile`) still report 11 backend crates (now 12 with `mneme-sync`) and 82 changes (now 93); `docs/implementation-state.json` is stale from `2026-11-22`; `mneme-core` has no `AGENTS.md`.
2. **Error-Prone 5-File Core Pin Ceremony:**
   - Pinning `mneme-core` requires manually updating 5 files (`Cargo.toml` ×12 crates, `Cargo.lock`, `crates/mneme-android/Cargo.lock` ×9 crates, `flake.nix:11`, `flake.lock`), with no automation script.
   - `scripts/verify-core-dependency.mjs:51-82` never checks `crates/mneme-android/Cargo.lock` or `flake.nix`, allowing Android lockfile drift, and hardcodes `ssh://git@github.com/...` despite `mneme-core` being public.
3. **Monolithic Octet Ratchet Collapse:**
   - `mneme/octet-baseline.json` (4,745 entries, 2.18 MB) has 0 entries for the 23 new `mneme-cli` modules, while `mneme-core/octet-baseline.json` (2,101 entries, 967 KB) required bulk post-merge regeneration.
   - `assertion_density` alone accounts for **53%** of both baselines (and 6 noisy warn lints account for >93%), causing constant merge conflicts in parallel swarms.
   - `mneme-core/dylint.toml` omits `core_source_scopes` for `mneme-kernel`/`mneme-core`/`mneme-datalog`, and both `dylint.toml` files retain dead entries (`renamed_imports`, `underscore_in_module_filename`).

# What Changes

- Archive the 6 completed OpenSpec changes, close the 2 stale re-pin tasks (and archive them), sync `acceptance/required-capabilities.json` so `loop-state.mjs verify` passes, update stale docs/counts, add `mneme-core/AGENTS.md`, and add a `check-docs.mjs` guard flagging 100%-complete unarchived changes.
- Add `scripts/pin-core.mjs <rev>` (`just pin-core <rev>`) to atomically update all 5 core pin files, extend `verify-core-dependency.mjs` to check all 5 files (including `crates/mneme-android/Cargo.lock` and `flake.nix`), and migrate `CORE_REPO_URL` to public HTTPS.
- Refactor Octet into a **3-tier sharded policy**: Tier 1 zero-baseline `deny` safety lints (with `core_source_scopes` in `mneme-core`), Tier 2 per-crate monotonic `octet-baseline/<crate>.json` (with CI check `len(new) <= len(base)`), and Tier 3 advisory noisy heuristics (`assertion_density`, `ambiguous_params`, `numeric_units`).
