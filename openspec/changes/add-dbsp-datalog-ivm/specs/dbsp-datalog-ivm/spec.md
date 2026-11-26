# DBSP Z-Set Incremental View Maintenance

## Purpose

Maintain materialized Datalog views in `ReplSession` and `mneme_datalog_repl` incrementally across committed workspace revisions using DBSP Z-set deltas (`+1` insertions / `-1` retractions) without reloading unchanged base facts or recomputing unaffected relations from scratch.

## ADDED Requirements

### Requirement: Revision-to-revision Z-set incremental view maintenance

`ReplSession::advance_to_revision` and `mneme_datalog_repl` action `advance` SHALL compute exact revision-to-revision Z-set deltas and incrementally maintain joins, unions, projections, stratified negation, aggregates, and bounded recursive fixpoints with results identical to full from-scratch evaluation at the target revision.

#### Scenario: Incremental advance across inserts, replacements, and forgets

- **GIVEN** an open `ReplSession` or `mneme_datalog_repl` session with active stratified and recursive rules at `rev_0`
- **WHEN** subsequent commits `rev_1` and `rev_2` insert, replace, or forget records and the caller advances the session
- **THEN** the session updates materialized views incrementally using strictly fewer work units than full from-scratch evaluation while returning identical rows, provenance, and coverage as a fresh build at `rev_2`.

#### Scenario: Bounded advance rollback on limit exhaustion

- **GIVEN** an open `ReplSession` with tight `ReplLimits`
- **WHEN** `advance_to_revision` exceeds `max_total_work` or `max_total_rows`
- **THEN** the session fails closed with `Error::LimitExceeded` and leaves its pinned revision and materialized relations unchanged.
