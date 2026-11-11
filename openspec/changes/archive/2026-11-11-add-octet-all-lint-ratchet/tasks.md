# Tasks: add-octet-all-lint-ratchet

## 1. All-lint configuration and baseline

- [x] 1.1 Add `dylint-all.toml` with all lints registered and generate the committed `octet-baseline.json` with the pinned runner over `--workspace --all-targets --all-features --ignore-rust-version --offline`.
- [x] 1.2 Add the `octet-all` Nix check using crane-vendored dependencies, Octet's wrapped runner, the all-lint config, and `--baseline`; include it in `nix flake check`.

## 2. Ratchet verification

- [x] 2.1 Verify the baseline accepts current findings, a new temporary finding fails both the local baseline run and the Nix check, and stale/fixed findings are reported.
- [x] 2.2 Keep the strict `octet` check clean; run the full gate set and record the accepted-debt counts and remaining families.
