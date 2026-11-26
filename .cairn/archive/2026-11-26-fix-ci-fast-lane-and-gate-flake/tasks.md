# Tasks

## Phase 1 — Strict Octet & Flake Fixes (`mneme`)
- [x] Fix `fallible_int_fallback` at `crates/mneme-cli/src/globalworkspace/query.rs:361` and the 3 test sites at `crates/mneme-eval/src/reader/experiment/runner.rs:2764,2778,3145`; verify `cargo-octet check -p mneme-cli -p mneme-eval` exits 0.
- [x] Fix the zombie-reap `ESRCH` race in `scripts/gate-process.mjs` and `scripts/test-candidate-gates.mjs:76-88` (poll for `ESRCH` or `/proc/<pid>/stat` state `Z`; synchronize PID emission before deadline), and stress-test 50× consecutively.
- [x] Add `test-candidate-gates.mjs` to `flake.nix:373` (`checks.loop-control`).

## Phase 2 — CI Workflow Hardening (`mneme` & `mneme-core`)
- [x] Add a Rats-free headless Rust/Octet/Pin PR job (`-p mneme-notes -p mneme-cli -p mneme-eval`) to `mneme/.github/workflows/verification.yml`.
- [x] Add `MNEME_REQUIRE_PATCHBAY=1` fail-closed mode to `mneme-core/crates/mneme-sync/tests/patchbay.rs:727-746` and wire both `just proofs` (cached `.lake`) and `patchbay` jobs into `mneme-core/.github/workflows/verify.yml`.
- [x] Verify `just check` and CI workflow YAML lint pass cleanly.
