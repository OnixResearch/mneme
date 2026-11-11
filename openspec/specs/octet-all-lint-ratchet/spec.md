# octet-all-lint-ratchet Specification

## Purpose
All-lint Octet registration with a committed baseline that fails on new
findings.

## Requirements

### Requirement: All lints are registered and checked

The repository SHALL register every Octet lint for a full-workspace,
all-target, all-feature check. Existing findings SHALL be accepted only through
a committed baseline keyed by stable finding identity.

#### Scenario: All lints run

- **WHEN** the `octet-all` check runs
- **THEN** no lint is disabled by the all-lint configuration
- **AND** the full workspace with all targets and features is checked

#### Scenario: New finding fails

- **WHEN** a change introduces a finding not present in the baseline
- **THEN** the check fails and names the new findings
- **AND** the strict `octet` check remains independent

### Requirement: Baseline is explicit debt

The baseline SHALL record the accepted stable findings and run metadata. The
repository SHALL record the accepted count, the stale/fixed behavior, and the
fact that the baseline is debt rather than a clean result.

#### Scenario: Current debt is accepted

- **WHEN** the current findings match the committed baseline
- **THEN** the check passes with accepted findings
- **AND** the accepted and stale counts are reported

#### Scenario: Fixed finding becomes stale

- **WHEN** a baselined finding no longer occurs
- **THEN** it is reported as stale
- **AND** the baseline can be regenerated to shrink debt
