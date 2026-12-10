# oracle-verdicts Specification

## Purpose

Define scoped, provenance-carrying oracle verdicts (both first-class schema v7 `oracle-verdict` records and backward-compatible entity/relation conventions), standing Datalog rules over `verdict/6`, `entity/3`, and `relation/3`, and read-only JSONL training export with authoritative retention enforcement.

## Requirements

### Requirement: Verdicts are scoped, provenance-carrying records
Oracle verdicts SHALL be recorded as first-class schema v7 `oracle-verdict` records (`RecordKind::OracleVerdict`) or backward-compatible entities of type `oracle_verdict` with `oracle_kind`, `artifact_digest`, `outcome` (`verified`, `falsified` or `inconclusive`) and `boundary_conditions`, linked to the hypothesis by the typed `hypothesis` reference or a `verifies`, `falsifies` or `inconclusive_for` relation. Mined or model-produced records SHALL carry `status = proposed`.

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

### Requirement: Typed schema v7 oracle-verdict records project to verdict/6 and enforce retention
First-class schema v7 `oracle-verdict` records (`RecordKind::OracleVerdict`) SHALL carry validated `oracle-kind`, `artifact-digest`, `outcome`, `hypothesis`, `artifact-sources`, optional `boundary-conditions` and `receipt`, and lifecycle `status`, projecting active verdicts into Datalog `verdict/6` and read-only JSONL exports while excluding retracted, rejected, superseded, suppressed, or forgotten verdicts.

#### Scenario: Retracting or forgetting a cited source excludes a schema v7 verdict
- **WHEN** a schema v7 `oracle-verdict` is retracted via replacement revision or a `SourceRevision` cited in its `artifact-sources` is forgotten via retention
- **THEN** the verdict is excluded from Datalog `verdict/6`, re-opens `open_hypothesis`, and is excluded or withheld from `mneme memory export-oracle-verdicts` including historical `--revision` and `--as-of` views
