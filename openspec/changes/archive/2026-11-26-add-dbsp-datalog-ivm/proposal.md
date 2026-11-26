# Add DBSP-Style Z-Set Incremental View Maintenance for Datalog & ReplSession

## Why

Today, every new vault commit leaves long-lived `ReplSession` instances pinned to a stale revision, forcing callers to open a brand-new session and reload all base extents plus re-evaluate all derived rules from scratch. Implementing DBSP-style Z-set incremental view maintenance (Budiu et al., VLDB 2023) lets `mneme-store` compute exact revision-to-revision record deltas and lets `mneme-datalog` propagate `+1`/`-1` Z-set deltas through joins, unions, projections, stratified negation, aggregates, and bounded recursive fixpoints without full base-fact reload.

## What Changes

- Add `RevisionDelta` and `Workspace::revision_delta` in `mneme-store` to extract exact record-level diffs between committed revisions from `record_membership` intervals and forgotten suppressions without reloading unchanged records.
- Add deterministic `ZSet<K>`, `IndexedZSet<K, V>`, and bilinear `delta_join` (`Δ(A ⋈ B) = (ΔA ⋈ B) + (A ⋈ ΔB) + (ΔA ⋈ ΔB)`) plus DBSP stratum/component incremental evaluation (`ReplSession::advance_to_revision`) in `mneme-datalog`.
- Expose the `advance` action on `mneme_datalog_repl` (contract version 1) in `mneme agent mcp` so long-lived MCP REPL sessions step across commits (`revision` optional, defaults to current head).
- Preserve all Mneme invariants: read-only evaluation, per-call `LocalSession` authorization, deletion-barrier enforcement across `Forget`, exact equivalence with from-scratch evaluation, and bounded work/row accounting with clean rollback on limit exhaustion.

## Capabilities

### New Capabilities

- `dbsp-datalog-ivm`: DBSP-style Z-set incremental view maintenance across workspace revisions for `ReplSession` and `mneme_datalog_repl`.

### Modified Capabilities

- None.

## Dependencies

- `add-datalog-mcp-repl` owns `ReplSession` and the `mneme_datalog_repl` MCP tool contract.
- `add-datalog-views` owns the stratified Datalog profile, rule validation, and provenance/coverage semantics.
