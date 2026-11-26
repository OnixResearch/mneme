# Datalog Views

## MODIFIED Requirements

### Requirement: Conditional derivation provenance

Each emitted derivation and materialized query row SHALL identify its rule
version, all premises used, revision/scope, temporal parameters, source
availability, and algebraic `epistemic` provenance (`accepted`, `proposed`, or
`rejected`) obeying `Accepted > Proposed > Rejected`. Explanations MUST
preserve conditional inference, independent support, and shared ancestry,
disclosing incomplete proof enumeration or support certificates, and `explain_missing`
MUST diagnose absent target ground atoms without promoting beliefs or mutating state.

#### Scenario: Explain a result with copied evidence

- GIVEN two summaries that both descend from one original episode
- WHEN a derived result is explained
- THEN the explanation lists its premises and common ancestor without presenting the summaries as two independent corroborating sources.

#### Scenario: Source bytes are pruned but a claim remains eligible

- GIVEN a retained assertion and provenance envelope whose original source bytes were pruned by policy
- WHEN a permitted query derives a result from that assertion
- THEN the result can retain that support while the explanation marks source content unavailable and does not fabricate a quote.

#### Scenario: Explain why a derived atom is missing without side effects

- **WHEN** a caller runs `mneme memory explain-missing` against a committed snapshot and rule bundle
- **THEN** the command returns deterministic JSON identifying missing base facts, blocking stratified negations, unmet constraints, or budget cutoffs while leaving the workspace revision unchanged
