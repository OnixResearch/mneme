## ADDED Requirements

### Requirement: Source-complete admitted-work assurance

The system SHALL bind every admitted archived change, baseline requirement/scenario, and task identity to its source digest as historical projection data, without making archived work ready, and SHALL bind native UI and installed-package candidate checks to the selected source-specific verification profile.

#### Scenario: Archived work remains historical while candidate gates are profile-bound

- **WHEN** an operator projects admitted OpenSpec work and selects a candidate verification profile
- **THEN** archived requirements, scenarios, and tasks appear only as source-bound history, and the selected profile includes its required native UI and installed-package gates
