# Design: Fix CI Fast Lane, Strict Octet Debt, & `test-candidate-gates` Flake

## 1. Fix Pre-Existing Strict Octet Breakage
- In `mneme/crates/mneme-cli/src/globalworkspace/query.rs:361`: `total_active_matches` (line 360) is already `usize_to_u64(ranked.len())?`. Compute `max_items_clamped = request.max_items.min(total_active_matches)` and convert via fallible `usize::try_from(max_items_clamped).map_err(...)` (zero `.unwrap_or(usize::MAX)` fallback).
- Replace the 3 test-only `u64::try_from(...).unwrap_or(u64::MAX)` calls in `mneme/crates/mneme-eval/src/reader/experiment/runner.rs:2764,2778,3145` with explicit `expect(...)` / helper conversion.

## 2. Eliminate `test-candidate-gates.mjs` Zombie `ESRCH` Race
- In `mneme/scripts/gate-process.mjs`: have `stopTree()` poll briefly (e.g. 5–10 ms ticks up to 500 ms) until signaled descendants are gone or in zombie state `Z` (checking `/proc/<pid>/stat`), before escalating to `SIGKILL`.
- In `mneme/scripts/test-candidate-gates.mjs:76-88`: wait for `stdout` to emit the background PID (or give an explicit startup window) before arming the 500 ms deadline, and assert termination via a bounded poll accepting `ESRCH` or `/proc/<pid>/stat` state `Z`.
- Wire `node scripts/test-candidate-gates.mjs` into `mneme/flake.nix:373` (`checks.loop-control`) so `nix flake check` and GitHub CI run the exact same tooling tests.

## 3. Rats-Free Headless PR CI + Core Proof & Patchbay Lanes
- **In `mneme/.github/workflows/verification.yml`:** Add a `headless-rust` job triggered on every PR & push that does not require `MNEME_RATS_DEPLOY_KEY`: builds and tests `-p mneme-notes -p mneme-cli -p mneme-eval`, runs `cargo fmt --check`, `clippy --all-targets --all-features -- -D warnings`, strict `cargo-octet`, and `node scripts/verify-core-dependency.mjs`.
- **In `mneme-core/.github/workflows/verify.yml`:**
  - Add a `kernel-proofs` job running `just proofs` with `.lake` cache so Lean 4 proofs are continuously gated on PRs.
  - Add `MNEME_REQUIRE_PATCHBAY=1` support in `crates/mneme-sync/tests/patchbay.rs:727-746` (failing closed instead of printing `skipped` when the env var is set) and run it in an explicit Linux CI job with `iproute2`/`nftables`.

## Verification Plan
- `cargo-octet check -p mneme-cli -p mneme-eval` exits 0 with 0 findings.
- Running `node scripts/test-candidate-gates.mjs` 50× consecutively under CPU load passes 50/50.
- `nix build --option builders "" ".#checks.x86_64-linux.loop-control"` executes `test-candidate-gates.mjs` and exits 0.
- `MNEME_REQUIRE_PATCHBAY=1 cargo test -p mneme-sync --test patchbay` runs all 5 real Linux-namespace scenarios and fails closed if prerequisites are stripped.
