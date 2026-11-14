## ADDED Requirements

### Requirement: Bounded complete retained histories

Retained-history materialization SHALL admit at most one million eligible record revisions and SHALL enforce that bound before decoding or retaining a revision beyond it. Exceeding the bound MUST return an explicit history-limit refusal, not a successful truncated map, empty answer or unexplained completeness claim. Current suppression and payload-integrity checks SHALL continue to apply to every admitted entry.

#### Scenario: A retained history exceeds the admitted entry bound

- **WHEN** another eligible revision would exceed the history bound
- **THEN** loading stops before that revision's payload is decoded and returns an explicit refusal without a partial history result.

#### Scenario: A payload within the exact bound is missing

- **WHEN** a history fits the admitted bound but requires a missing or corrupt payload
- **THEN** it reports the existing integrity or current-barrier outcome rather than hiding the defect as a history-limit refusal.
