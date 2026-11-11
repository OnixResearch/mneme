# Tasks: expand-octet-full-workspace

## 1. Scope and lint floor

- [x] 1.1 Set the Octet runner scope to `--workspace --all-targets --all-features`, materialize the Rats vendor tree, and include native UI inputs in the Nix check.
- [x] 1.2 Enable `fallible_int_fallback` and `usize_in_public_api` as deny-level lints and replace sentinel conversions with `StoreError::ValueOutOfRange`/`DocumentError` propagation.

## 2. Typed interfaces and findings

- [x] 2.1 Replace remaining raw `bool` parameters with typed filters/options and remove public bool conversion helpers.
- [x] 2.2 Fix ambient-clock and remaining conversion findings with narrow reasoned allowances or proper error paths; verify no `unused_variables` findings remain.

## 3. Verification

- [x] 3.1 Run the full-workspace Octet check locally and through the Nix `octet` check, then run the complete gate set and record the all-lint rollout boundary.
