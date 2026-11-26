# datalog-join-planning Specification

## Purpose

Execute Datalog positive joins and stratified negations deterministically using bound-column lookups and cardinality-aware greedy body planning while preserving identical rows, provenance order, coverage, and work accounting.

## Requirements

### Requirement: Deterministic indexed joins and greedy body planning

The Datalog engine SHALL execute positive joins and stratified negations using
deterministic bound-column lookups and greedy cardinality-aware body ordering,
charging index builds, probes, and visited candidate rows against the configured
work budget while preserving identical rows, row order, derivation support
order, coverage, and exhaustiveness flags.

#### Scenario: Unfactored multi-atom rule completes within default limits

- **WHEN** an unfactored five-atom entity and relation rule with stratified negation runs over a 194-record workspace under default limits (`max_work: 100_000`)
- **THEN** join planning and indexed lookups complete exhaustively within budget with identical rows and derivation support to manually factored rules

#### Scenario: Permuted rule bodies preserve results and provenance order

- **WHEN** a multi-atom rule's body literals are permuted across different written orders with bounded `max_supports_per_fact`
- **THEN** every permutation returns identical rows, `supports` provenance order, coverage, and exhaustiveness flags
