## 1. Store Revision Delta & DBSP Z-Set Engine (`mneme-core`)

- [x] 1.1 Add `RevisionDelta` and `Workspace::revision_delta` in `mneme-store`.
- [x] 1.2 Implement `ZSet<K>`, `IndexedZSet<K, V>`, `delta_distinct`, and bilinear `delta_join` in `mneme-datalog::zset`.
- [x] 1.3 Implement DBSP stratum/component incremental maintenance (joins, unions, projections, stratified negation, aggregates, and bounded recursive fixpoint traces) plus `ReplSession::advance_to_revision` in `mneme-datalog`.

## 2. MCP REPL Advance Action (`mneme-cli`)

- [x] 2.1 Add `advance` action to `mneme_datalog_repl` in `mneme-cli::agentcmd::datalog_repl` accepting optional `revision` (defaults to current head).

## 3. Verification

- [x] 3.1 Verify exact equivalence between incremental `rev_0 -> rev_1 -> rev_2` maintenance (inserts, replacements, cycle retractions, and forgets) and full from-scratch evaluation at `rev_2`, plus work-unit reduction assertions in `mneme-datalog`.
- [x] 3.2 Add MCP conformance test for `mneme_datalog_repl` `advance` across commits in `mneme-cli/tests/agent.rs`.
