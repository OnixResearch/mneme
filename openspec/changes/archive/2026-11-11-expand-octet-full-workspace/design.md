# Design: full-workspace Octet gate

## Decisions

### Scope

`default_scope = ["--workspace"]` plus `--all-targets --all-features` checks
every workspace crate, integration test, and binary target. The Nix
`mkConsumerCheck` source materializes the ignored Rats tree so Cargo can resolve
the desktop members. Native build inputs cover the desktop's Wayland/X11
dependencies because `--all-targets` compiles those crates.

### Enabled lint floor

`dylint.toml` remains consumer-owned. In addition to the previous starter set,
this change enables and denies:

- `fallible_int_fallback`
- `usize_in_public_api`

Both produced findings in the store, Datalog, document, recall, Prolog, and
desktop crates. Findings are corrected rather than baselined:

- database i64/u64/usize conversions use `db_i64`, `db_u64`, `db_usize`, and
  `db_u32`, which return `StoreError::ValueOutOfRange`;
- span conversions in document extraction return `DocumentError::Invalid`;
- time budgets clamp `u128` milliseconds to `u64` before constructing
  `Duration`;
- the remaining public `usize` positions/counts/limits carry a narrow
  `#[allow(unknown_lints, usize_in_public_api)]` with the std-shaped or
  collection-sized reason, so the lint still catches new public API surface.

### Boolean parameters

Raw `bool` parameters are replaced with typed values instead of suppressed:
`ReferenceValidation`, `RetentionLocationUpdate`, `BeliefFilter`,
`ThemeMode`, and `Selected`. The conversion helpers that took a bool were
removed because Octet correctly treats a public `fn(bool)` helper as the same
problem.

### Timing shells

`ambient_clock` remains denied. The explicit shell boundaries that need wall
time carry a narrow allowance with the reason: document include/render
deadlines, Datalog evaluation budgets, recall budgets, the Prolog worker, the
CLI report timestamp, and the desktop preview cache timestamp. The store's
`SystemClock` adapter carries the same reasoned allowance.

### Configuration warnings are findings

Octet reports rustc integration errors and `unused_variables` as findings; the
gate therefore also enforces a clean compile under its toolchain. Unused
bindings introduced during the conversion cleanup were removed.

### Full lint catalog boundary

Enabling all 72 lints today reports 3343 findings (2079 `non_trait_imports`,
219 `no_unwrap`, 171 `explicit_defaults`, 149 `path_segment_repetition`, 141
`unbounded_collection_growth`, 119 `function_length`, and smaller families).
Those families remain in `disabled_lints` with rollout reasons. This change
claims a clean full-workspace run for the enabled profile, not a clean all-lint
catalog; enabling each family is a separate reviewed ratchet.

## Risks

- The full target build is slower and requires native UI libraries in the check.
- Narrow allowances can outlive their reason; each names the invariant that
  makes the conversion/position safe.
- The 55 disabled families are real debt. The measured count is recorded so a
  future ratchet starts from an honest baseline rather than a claim of
  completeness.
