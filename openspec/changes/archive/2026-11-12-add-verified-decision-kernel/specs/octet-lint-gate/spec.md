# octet-lint-gate

## ADDED Requirements

### Requirement: Workspace-wide consumer configuration

The workspace SHALL carry a consumer-owned `dylint.toml` and
`[workspace.metadata.octet]` runner policy. The scope SHALL be the whole
workspace with all targets and all features. Every disabled lint SHALL be named
with a rollout reason and every lint the strict profile leaves below deny level
SHALL be named with its level. No unknown lint names SHALL be used, and the
strict check SHALL use no baseline: accepted debt is recorded only by the
all-lint ratchet's committed baseline.

#### Scenario: Configuration scopes the whole workspace

- **WHEN** the runner executes without explicit package flags
- **THEN** it checks every workspace crate with `--all-targets --all-features`
- **AND** the disabled-lint list and the lint levels are explicit in `dylint.toml`

#### Scenario: Strict findings are fixed, not baselined

- **WHEN** a deny-level lint reports a finding in any workspace crate
- **THEN** the source is corrected or a narrow reasoned allow is recorded
- **AND** no baseline file suppresses the finding in the strict check

## MODIFIED Requirements

### Requirement: Reproducible Nix check

`nix flake check` SHALL include an `octet` check that runs the pinned runner
over the locked dependency set for the configured scope. A failing finding
SHALL fail the check.

#### Scenario: Flake check runs Octet

- **WHEN** `nix flake check --no-write-lock-file` runs
- **THEN** the `octet` consumer check executes for the whole workspace
- **AND** its failure fails the flake check

#### Scenario: Clean scope passes

- **WHEN** the configured scope has no deny-level findings
- **THEN** the Octet check succeeds

## REMOVED Requirements

### Requirement: Consumer-owned configuration

**Reason**: It fixed the scope to the first adoption, the `mneme-core` library
with `--lib`, which the workspace-wide gate replaced.

**Migration**: Use "Workspace-wide consumer configuration"; the strict profile
and its lint levels live in `dylint.toml`, the all-lint profile in
`dylint-all.toml`.
