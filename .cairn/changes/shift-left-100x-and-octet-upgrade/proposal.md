# Why

Mneme's verification feedback loop suffers from four compounding bottlenecks that push defect detection late into CI rather than sub-second local feedback:

1. **Inverted headless dependency graph:** `mneme-cli` and `mneme-eval` depend on `mneme-desktop` (which pulls `iced`, private `vendor/rats`, and X11/Wayland/ALSA), forcing every CLI and headless evaluation edit to rebuild the desktop stack.
2. **80 separate Rust integration test binaries + default `ld` linker:** Compiling and linking 80 standalone integration test executables (`54` in `mneme-cli`, `11` in `mneme-desktop`, `10` in `mneme-eval`, `5` in `mneme-notes`) dominates edit-test turnaround.
3. **Uncached Crane/Nix builds and double-pass Dylint CI:** `flake.nix` rebuilds ~300 external dependencies without a shared `craneLib.buildDepsOnly` `cargoArtifacts` derivation, and CI compiles the entire workspace twice under Dylint (`octet` with `dylint.toml` plus `octet-all` via `cp dylint-all.toml dylint.toml`).
4. **Under-enforced Octet catalog and un-audited clones:** `dylint.toml` left `60` of `77` pinned Octet lints disabled even though `27` of them already stood at `0` findings in `octet-baseline.json` (excluding `excessive_file_length`, whose baseline count relies on `excessive_file_length_max = 5000` in `dylint-all.toml`), and Mneme had not yet run upstream `OnixResearch/octet` (`1a8d55c0`) Tier-0 pure-`syn` `guard` or Vein `seams` clone/drift analysis.

Shifting checks left into sub-second local hooks, headless crate boundaries, consolidated test harnesses, and a tightened `dylint.toml` ratchet delivers order-of-magnitude faster feedback with zero behavioral regression.

# What Changes

- **Headless domain extraction (`crates/mneme-app`):** Extract pure headless `model/`, `notes/`, and `preview/` modules out of `mneme-desktop`, re-export them from `mneme-desktop` for full compatibility, and gate `mneme-eval`'s desktop-UI suites behind a `desktop-ui` feature so `mneme-cli` and headless `mneme-eval` build with zero `iced`/`ratcore` dependencies.
- **Consolidated test harnesses & fast linking:** Consolidate the `80` standalone integration test binaries into `1` integration harness per crate (`4` binaries total) and enable `mold` on `x86_64-unknown-linux-gnu` via `.cargo/config.toml`.
- **Cached Nix/Crane + Tier-0 `guard`/`seams` pipeline:** Share `cargoArtifacts = craneLib.buildDepsOnly` across `flake.nix` packages and checks, add `just guard` / `just seams` / `just test-fast`, and wire Rats-free Tier-0 `octet-guard` into CI.
- **Octet `1a8d55c0` audit, `dylint.toml` zero-finding ratchet, and `mneme-notes` seam/guard burndown:**
  - Audit all `667` Rust source files across the workspace plus `3` Nickel workflow/claim files with `cargo-octet` `1a8d55c0` (`0.1.1-rc.1`) `guard` and `seams --algo-equiv --semantic-drift`.
  - Promote `27` zero-finding disabled lints in `dylint.toml` to `deny` (raising `deny`-enforced lints from `8` to `35` and cutting `disabled_lints` from `60` to `33`) with zero new lint errors across `mneme-notes`, `mneme-tablet`, `mneme-desktop`, and `mneme-eval`.
  - Burn down all production Tier-0 `--pure-core` `guard` findings in `crates/mneme-notes/src/` (`4 -> 0`) and eliminate all exact clones (`4 -> 0`), literal clones (`2 -> 0`), and duplicated prefix/paging/line-classification seams (`28 -> 19` total diagnostics).
  - Record verified upstream `OnixResearch/octet` (`1a8d55c0`) gaps under the Rising-Tide Mandate.

# Kill Gate & Non-Claims

- **Pre-registered adoption gates:**
  - `crates/mneme-notes/src/` achieves `0` production `cargo-octet guard --pure-core` findings, `0` `vein/exact-clone` diagnostics, and `0` `vein/literal-clone` diagnostics with zero public API changes.
  - All `27` promoted `deny` lints in `dylint.toml` produce `0` findings under pinned `cargo-octet check` across the workspace (`mneme-notes`, `mneme-tablet`, `mneme-desktop`, `mneme-eval`, and `mneme-cli`).
  - `cargo tree -p mneme-cli` (default features) contains zero `mneme-desktop`, `iced`, or `ratcore` edges.
  - Integration test binaries drop from `80` to `4` with zero test deletions.
  - `cargo fmt --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo nextest run`, `node scripts/check-repo-policy.mjs`, and `node scripts/check-docs.mjs` all pass.
- **Non-claims:**
  - `rust-analyzer.json` and `.vscode/settings.json` are intentionally deferred until `flake.nix` bumps to `OnixResearch/octet` `1a8d55c0` (adding `--message-format` support) and upstream `cargo octet ide-config` supports workspace `dylint.toml` mode instead of forcing `--profile robust`.
  - Pre-existing `fallible_int_fallback` errors in `crates/mneme-cli/src/epistemic_diff.rs` (already `deny` prior to this change) and upstream `guard`/`seams` external test-module false positives (`*/tests.rs`) are tracked separately rather than worked around locally.
