# datalog-free-join Specification

## Purpose

Evaluate multi-atom positive Datalog rule bodies with stratified negation and comparisons using worst-case optimal deterministic Free Join sorted-trie intersection without intermediate binary-join blowup.

## Requirements

### Requirement: Worst-case optimal deterministic Free Join evaluation

The Datalog engine SHALL evaluate multi-atom positive rule bodies with
stratified negation and comparisons using deterministic sorted `BTreeMap` tries,
multi-way minimum-cardinality trie intersection, and early filter pushdown,
charging trie builds, probes, visited keys, and filters against the work budget
while preserving identical rows, row order, derivation support order, coverage,
and exhaustiveness flags.

#### Scenario: Cyclic triangle and 4-clique queries complete under default limits

- **WHEN** cyclic triangle or 4-clique graph queries with high-degree hubs run under default limits (`max_work: 100_000`, `max_result_rows: 1_000`)
- **THEN** Free Join completes exhaustively without intermediate binary-join blowup and emits identical rows and derivation support to binary indexed evaluation under raised limits

#### Scenario: Acyclic and seeded cyclic queries match binary and naive semantics

- **WHEN** acyclic multi-atom rules, self-joins, stratified negations, comparisons, aggregates, and seeded cyclic programs execute under bounded `max_supports_per_fact`
- **THEN** Free Join produces identical rows, `supports` provenance order, truncation flags, coverage, and exhaustiveness status without regressing acyclic work
