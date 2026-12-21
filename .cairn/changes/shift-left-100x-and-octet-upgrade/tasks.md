# Tasks

## Wave 1: Shift-Left Foundation & Octet Ratchet
- [x] Run full Tier-0 `cargo-octet guard` (`--pure-core` on `mneme-notes`, workspace `.rs` and `.ncl`) and Vein `cargo-octet seams --algo-equiv --semantic-drift` audit using `OnixResearch/octet` `1a8d55c0`.
- [x] Burn down all `4` production Tier-0 `guard --pure-core` findings and all `exact-clone` (`4 -> 0`), `literal-clone` (`2 -> 0`), and shared-prefix/paging/line-kind seams (`28 -> 19`) in `crates/mneme-notes/src/`.
- [x] Audit `dylint.toml` against `octet-baseline.json` (`8,862` findings) and promote all `27` zero-finding disabled lints (excluding `excessive_file_length`) to `deny`, raising enforced `deny` lints from `8` to `35` and verifying live with pinned `cargo-octet check`.
- [ ] Land `crates/mneme-app` headless extraction (`app-extract`), `80 -> 4` integration test consolidation + `mold` (`test-harness`), and Crane `buildDepsOnly` + Tier-0 `guard`/`seams` CI/justfile wiring (`build-shift-left`).
- [ ] Fix pre-existing `fallible_int_fallback` errors in `crates/mneme-cli/src/epistemic_diff.rs` (`6` findings on `main`).

## Wave 2: Upstream `OnixResearch/octet` Rising-Tide Fixes
- [ ] Fix `cargo-octet/src/guard.rs` and `vein_seams.rs` upstream to recognize external test modules (`*/tests.rs`, `*_tests.rs`, `*/tests/*.rs`) when `tests=excluded`.
- [ ] Add multi-path / directory / `--changed-only` support to `cargo octet guard`.
- [ ] Add `--config PATH`, single-pass deny+baseline evaluation, and crate-sharded baselines to `cargo octet check` to eliminate double Dylint compilation in CI.
- [ ] Add workspace `dylint.toml` mode to `cargo octet ide-config` so `rust-analyzer.json` can be checked in without overriding Mneme's consumer config with `--profile robust`.

## Wave 3: Workspace Burn-Down & IDE Activation
- [ ] Burn down the `10` low-count lints (`<= 10` findings each, `51` findings total in `octet-baseline.json`) and promote them to `deny` (`35 -> 45`).
- [ ] Burn down `mneme-cli`, `mneme-eval`, and `mneme-desktop` `vein/exact-clone` and `vein/algo-equiv` seams.
- [ ] Bump `flake.nix` `octet` input past Wave 2 fixes and check in policy-clean `rust-analyzer.json`.
