# octet-workspace-gate Specification

## Purpose
The required, repository-wide Octet check and its deny-level configuration.

## Requirements

### Requirement: Full-workspace required check

The Octet gate SHALL check every workspace crate, binary, and integration-test
target with all features, using the pinned runner and locked dependencies. The
check SHALL be part of `nix flake check` and SHALL fail the build on a finding.

#### Scenario: Every crate is checked

- **WHEN** the Octet check runs
- **THEN** it compiles and lints the full workspace with `--all-targets --all-features`
- **AND** a finding in any crate fails the check

#### Scenario: Nix check fails closed

- **WHEN** `nix flake check` runs
- **THEN** the `octet` check executes over the prepared source
- **AND** a non-clean result fails the flake check

### Requirement: Deny-level integer and API lints

`fallible_int_fallback` and `usize_in_public_api` SHALL be deny-level. Database
and document conversions SHALL propagate explicit out-of-range errors rather
than sentinel fallbacks, and any remaining public `usize` SHALL carry a narrow
reasoned allowance.

#### Scenario: Database conversion overflows are errors

- **WHEN** a stored integer cannot convert to the requested integer type
- **THEN** the store returns `StoreError::ValueOutOfRange`
- **AND** no sentinel value is substituted

#### Scenario: Public usize is justified

- **WHEN** a public API exposes `usize`
- **THEN** it either mirrors a standard collection/index/position API or carries a narrow reasoned allowance
- **AND** the lint remains enabled for new API surface

### Requirement: Typed boolean interfaces

Public functions SHALL NOT take bare `bool` parameters to encode distinct
policy or mode choices; they SHALL use typed filters, options, or modes. Public
bool conversion helpers SHALL NOT reintroduce the same surface.

#### Scenario: Boolean policy is typed

- **WHEN** a function chooses between validation, retention, belief, theme, or selection modes
- **THEN** the choice is a named struct or enum
- **AND** no public `fn(... bool ...)` helper exists solely to convert it

### Requirement: Timing shells are explicit

Direct system-clock or elapsed-time reads SHALL be confined to named shell
functions with a narrow reasoned allowance; core policy code SHALL remain
clock-injected.

#### Scenario: Wall-clock budget is a shell boundary

- **WHEN** a deadline is measured with `Instant::now`
- **THEN** the enclosing shell function carries the allowance and states why
- **AND** core crates still receive clocks or limits as inputs

### Requirement: Full lint catalog remains an explicit rollout

The repository SHALL record the measured all-lint finding counts and SHALL keep
disabled families explicit with rollout reasons. A clean full-workspace result
SHALL NOT be presented as a clean all-72-lint catalog.

#### Scenario: Disabled families are explicit

- **WHEN** the consumer profile is reviewed
- **THEN** every disabled lint is named in `dylint.toml` with a reason
- **AND** the measured all-lint total is documented
