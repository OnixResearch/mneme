# Datalog Views

## MODIFIED Requirements

### Requirement: Bounded execution and partial results

The adapter SHALL enforce configured execution and result limits, execute
multi-atom joins and stratified negations deterministically using Free Join
multi-way sorted-trie intersection with cardinality-aware planning (and indexed
lookups for single-atom rules), and return complete, partial, timeout,
cancelled, or failed status. Partial output MUST be non-exhaustive and contain
only verified positive rows; incomplete negating or aggregate evaluations MUST
NOT yield absence-based results or complete materializations.

#### Scenario: Cyclic triangle and 4-clique queries complete under default limits

- **WHEN** cyclic triangle or 4-clique graph queries with high-degree hubs run under default limits (`max_work: 100_000`, `max_result_rows: 1_000`)
- **THEN** Free Join completes exhaustively without intermediate binary-join blowup and matches binary evaluation results

#### Scenario: Unfactored multi-atom rule completes within default limits

- **WHEN** an unfactored five-atom entity and relation rule with stratified negation runs over a 194-record workspace under default limits (`max_work: 100_000`)
- **THEN** Free Join completes exhaustively within budget with identical rows and derivation support to manually factored rules

#### Scenario: Recursive query exhausts its budget

- **WHEN** a supported query that exceeds its work or wall-clock budget
- **THEN** execution stops with timeout or partial status and no empty result is represented as proof of absence

#### Scenario: Cancel an evaluation

- **GIVEN** an active query
- **WHEN** cancellation is requested
- **THEN** the adapter terminates or isolates the work, returns cancelled status, and keeps other workspace operations available
