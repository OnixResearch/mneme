# Design: DBSP Z-Set Incremental View Maintenance

## Architecture

1. **Store differential membership (`mneme-store::Workspace::revision_delta`)**:
   - Queries `record_membership` intervals opening/closing between `from_sequence` and `to_sequence` in a single read transaction, returning removed `ManifestRecord`s, verified newly added `RecordEnvelope`s, and active forgotten suppressions without reading unchanged or forgotten payload blobs from disk.
2. **DBSP Z-set algebra & IVM engine (`mneme-datalog::zset`, `ivm`)**:
   - `ZSet<K>`: deterministic `BTreeMap<K, i64>` with immediate zero-weight compaction (`+1` inserts, `-1` retractions).
   - `IndexedZSet<K, V>` and `delta_join`: bilinear join delta `(ΔA ⋈ B_prev) + (A_prev ⋈ ΔB) + (ΔA ⋈ ΔB)`.
   - `delta_distinct`: O(`|Δ|`) incremental set projection from pre-distinct multiset state.
   - Stratified negation: antijoin delta `Δ(B ▷ N) = ΔB - Δ(B ⋈ S(N))`.
   - Bounded recursive fixpoints: per-iteration DBSP round trace (`rounds[0..K]`) maintaining exact least fixpoints across inserts, replacements, retractions, and broken cycles.
   - `BaseSnapshot` incremental delta (`advance_base_snapshot`): BFS over reverse record dependencies from changed/suppressed/forgotten seeds to emit exact base `ZSet` deltas and refresh provenance only for impacted keys.
3. **REPL & MCP wiring (`ReplSession::advance_to_revision`, `mneme_datalog_repl` action `advance`)**:
   - Steps an active session to an explicit revision or current head, reuses unaffected derived predicates, enforces `ReplLimits` with rollback on limit exhaustion, and updates `served_revision` and `eligibility_generation`.
