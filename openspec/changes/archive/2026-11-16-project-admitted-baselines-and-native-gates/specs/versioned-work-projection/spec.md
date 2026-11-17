## ADDED Requirements

### Requirement: Complete archived baseline history
The projection SHALL represent every admitted archived change with its exact package and task-source digests and stable task identities, and every `openspec/specs/*/spec.md` baseline with its exact digest and stable requirement/scenario identities. Archived identities SHALL remain history, never runnable work.

#### Scenario: Fully archived plan has no ready baseline work
- **WHEN** discovery reads a plan whose changes are all implemented and archived
- **THEN** it SHALL retain their change/task/spec identities and SHALL emit no unfinished slice from that baseline

#### Scenario: All capability baselines are represented exactly once
- **WHEN** discovery reads the admitted plan and current baseline spec tree
- **THEN** every archived capability's requirement and scenario identity SHALL appear once with its spec path and exact digest, without duplicates or omissions

#### Scenario: Changed archived task or baseline specification invalidates its version
- **WHEN** bytes in an archived task source or capability baseline spec change
- **THEN** the affected task or obligation version SHALL change or projection SHALL refuse the source, without transferring prior acceptance
