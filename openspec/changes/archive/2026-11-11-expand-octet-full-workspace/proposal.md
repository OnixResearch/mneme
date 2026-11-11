# Expand the Octet gate to the full workspace

## Why

The first Octet adoption checked only `mneme-core --lib`. That left the store,
documents, Datalog, recall, Prolog, API, consolidation, desktop, CLI, and
evaluation crates outside the required gate, and it did not enforce
`fallible_int_fallback` or `usize_in_public_api`. The repository now has a clean
full-workspace result, so the requirement can cover every crate and target
instead of a single core crate.

## What Changes

- Set `[workspace.metadata.octet]` to `--workspace` with
  `--all-targets --all-features --ignore-rust-version`.
- Enable `fallible_int_fallback` and `usize_in_public_api` as deny-level lints
  and fix their findings:
  - SQLite boundary conversions propagate `StoreError::ValueOutOfRange` instead
    of sentinel fallbacks;
  - public collection/index/position APIs carry narrow reasoned allowances
    rather than a global disable.
- Replace raw `bool` parameters in the remaining public functions with typed
  filters/options (`ReferenceValidation`, `RetentionLocationUpdate`,
  `BeliefFilter`, `ThemeMode`, `Selected`).
- Narrow `random_hex` to `u32`; keep usize only where it mirrors a standard
  collection or a local entry count, with a reasoned allowance.
- Fix ambient-clock findings at explicit timing shells with narrow allowances
  and remove unnecessary fallible conversions where the source type is already
  wide enough.
- Rename the Nix check to `octet` and run it over the whole workspace with all
  targets and features.

## Capabilities

### New Capabilities

- `octet-workspace-gate`: The required, repository-wide Octet check and its
  deny-level configuration.

### Modified Capabilities

None. The consumer lint profile keeps its explicit disabled families; this
change expands scope and enables two previously deferred lints.

## Impact

Every crate is now compiled and linted by the pinned Octet runner with all
targets and features. No runtime behavior changes beyond corrected error paths
for out-of-range database values. The all-72 lint catalog still reports a
measured 3343 findings across the workspace; those families remain explicitly
disabled rollout debt, not silently claimed.

## Dependencies

- [add-octet-lint-gate](../2026-11-11-add-octet-lint-gate/proposal.md)
  supplies the pinned runner, consumer configuration, and Nix check helper.
