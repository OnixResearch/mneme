# versioned-work-projection Specification

## Purpose
How the admitted plan and OpenSpec packages are projected into deterministic, versioned work and obligation identities with readiness diagnostics but no acceptance authority.

## Requirements

### Requirement: Deterministic source-bound work projection
The CLI SHALL project every admitted capability and its applicable task, requirement, and scenario identities without duplicating archived work. Each active slice SHALL bind the exact task, specification sources, mapping, parent capability, prerequisite work versions, and verification profile into a versioned identity. Unchanged source SHALL produce the same identity on repeated discovery.

#### Scenario: Archived baseline yields no invented work
- **WHEN** the admitted plan and archive tree describe only completed capabilities
- **THEN** projection SHALL retain their source identities as historical baseline and SHALL emit no unfinished baseline slice

#### Scenario: Changed task or specification invalidates its work version
- **WHEN** an active task line, specification, mapping, parent capability, prerequisite, or profile changes
- **THEN** projection SHALL emit a different work version or a bounded refusal and SHALL NOT transfer old local status or acceptance

### Requirement: Fail-closed slice mapping and readiness
The CLI SHALL require an explicit mapping from every active task to known requirement/scenario identities, exact prerequisites, and an admitted profile. Missing or ambiguous dependencies, duplicate identities, cycles, invalid archives, invalid package sources, or unsupported versions SHALL produce bounded diagnostics rather than runnable work.

#### Scenario: Checked task remains unaccepted
- **WHEN** a repository task checkbox is changed to checked or an archive/progress file is edited
- **THEN** projection MAY report that repository status but SHALL keep accepted false and SHALL emit no trusted receipt

#### Scenario: Prerequisite receipt is unavailable
- **WHEN** a slice names a prerequisite whose expected work version has no trusted external receipt
- **THEN** the dependent slice SHALL remain blocked while independent slices retain their own readiness observations
