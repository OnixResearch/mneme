# octet-lint-gate Specification

## Purpose
A pinned Octet runner, consumer configuration, and scoped flake check for the
Rust workspace.

## Requirements

### Requirement: Pinned Octet dependency

The repository SHALL pin one Octet revision as a flake input and expose its
`cargo-octet` runner in the development shell and as a flake app. The gate SHALL
use that pinned runner, not a host-installed version or an unpinned checkout.

#### Scenario: Dev shell exposes the pinned runner

- **WHEN** the development shell is entered
- **THEN** `cargo octet` resolves to the pinned Octet runner

#### Scenario: Flake app runs the runner

- **WHEN** `nix run .#octet -- check` is executed
- **THEN** the pinned runner runs the check

### Requirement: Consumer-owned configuration

The workspace SHALL carry a consumer-owned `dylint.toml` and
`[workspace.metadata.octet]` runner policy. The initial scope SHALL be the
`mneme-core` library with `--lib`; every disabled lint SHALL be named with a
rollout reason, and no unknown lint names or hidden baselines SHALL be used.

#### Scenario: Configuration scopes the first adoption

- **WHEN** the runner executes without explicit package flags
- **THEN** it checks `mneme-core --lib`
- **AND** the disabled-lint list is explicit in `dylint.toml`

#### Scenario: Findings are fixed, not baselined

- **WHEN** an enabled lint reports a finding in the scoped crate
- **THEN** the source is corrected or a narrow reasoned allow is recorded
- **AND** no baseline file suppresses the finding

### Requirement: Reproducible Nix check

`nix flake check` SHALL include an `octet-core` check that runs the pinned
runner over the locked dependency set for the configured scope. A failing
finding SHALL fail the check.

#### Scenario: Flake check runs Octet

- **WHEN** `nix flake check --no-write-lock-file` runs
- **THEN** the Octet consumer check executes for `mneme-core`
- **AND** its failure fails the flake check

#### Scenario: Clean scope passes

- **WHEN** the configured scope has no enabled findings
- **THEN** the Octet check succeeds
