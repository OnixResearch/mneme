## ADDED Requirements

### Requirement: Verdicts are scoped, provenance-carrying records
Oracle verdicts SHALL be recorded as entities of type `oracle_verdict` with `oracle_kind`, `artifact_digest`, `outcome` (`verified`, `falsified` or `inconclusive`) and `boundary_conditions`, linked to the hypothesis by a `verifies`, `falsifies` or `inconclusive_for` relation. Mined or model-produced records SHALL carry `status = proposed`.

#### Scenario: A falsified verdict has a boundary
- **WHEN** a verdict falsifies a hypothesis under a context
- **THEN** `falsified_under(Hypothesis, Context)` holds only for that context

### Requirement: No-go denials carry their blocker
A negative result SHALL record `denied_because(Hypothesis, Blocker)`. The standing bundle SHALL derive `unblocked_retest_candidate(Hypothesis, Blocker, NewUnblocker)` when `mitigates(NewUnblocker, Blocker)` exists and `retested_with(Hypothesis, NewUnblocker)` does not.

#### Scenario: A retest already ran
- **WHEN** `retested_with(H, X)` exists
- **THEN** no candidate is derived for `(H, _, X)`
- **AND** candidates remain derived rows, never executed actions

### Requirement: Open hypotheses exclude decided ones
`open_hypothesis` SHALL list hypothesis entities with neither a `verifies` nor a `falsifies` verdict; an `inconclusive_for` verdict leaves the hypothesis open.

#### Scenario: Inconclusive verdict
- **WHEN** the only verdict is inconclusive
- **THEN** the hypothesis is still open
