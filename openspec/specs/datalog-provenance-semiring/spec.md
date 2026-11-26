# datalog-provenance-semiring Specification

## Purpose

Track algebraic epistemic provenance (`Accepted > Proposed > Rejected`) across Datalog joins and unions, and expose bounded read-only Why-Not explanations for absent target ground atoms.

## Requirements

### Requirement: Algebraic epistemic provenance semiring

`mneme-datalog` SHALL track an `EpistemicStatus` semiring element (`Accepted >
Proposed > Rejected`) on every premise, derivation, and materialized row, where
join (`×`) takes the weakest premise (`Accepted × Proposed = Proposed`,
`Rejected × Accepted = Rejected`) and union (`+`) takes the strongest
independent derivation (`Proposed + Accepted = Accepted`).

#### Scenario: Non-promotion across mixed premises and strongest-support union

- **WHEN** a rule joins an `Accepted` premise with a `Proposed` premise, and a second independent rule derives the same tuple from `Accepted` premises
- **THEN** the mixed derivation carries `Proposed` epistemic provenance while the unioned row converges deterministically to `Accepted`, even if `supports` is truncated by `max_supports_per_fact`

### Requirement: Bounded read-only Why-Not provenance

`mneme-datalog` and `mneme memory explain-missing` SHALL provide a bounded,
read-only Why-Not explanation for a target ground atom over a pinned build,
reporting missing base or derived facts, blocking stratified negation with its
supporting derivations, unmet rule body constraints, or budget/coverage cutoffs
without mutating canonical records or exceeding configured bounds.

#### Scenario: Explain missing ATMS verdict candidate across missing premise, negation blocker, and budget cutoff

- **WHEN** `explain_missing` inspects an ATMS oracle-verdict fixture for an unmitigated candidate, a candidate already `retested_with` the unblocker, and a build stopped by work or row budget limits
- **THEN** it reports `missing_base_fact` for the missing `mitigates` edge, `blocking_negation` with the `retested` derivation for the already-retested candidate, and `budget_cutoff` for the stopped build
