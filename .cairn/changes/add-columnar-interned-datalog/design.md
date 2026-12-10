# Design: Columnar Interned Datalog, Demand-Driven Recursion, and Persistent Standing Views

## 1. Dense Value & Provenance Interning (`mneme-datalog`)

Replace `FactKey = Vec<mneme_core::Value>` and `BTreeMap<FactKey, FactData>` in `crates/mneme-datalog/src/engine.rs` with an evaluation-scoped (and standing-view-persisted) interner:

- **`SymbolTable`:**
  - Maps `mneme_core::Value -> ValueId(u32)` with deterministic lexicographic ID assignment or explicit canonical-order sort keys so external row ordering remains bit-for-bit identical to the existing `BTreeMap<FactKey, _>` ordering.
  - Separate dense tables for `SourceKeyId(u32)`, `RecordIdIdx(u32)`, and `VaultId(u16)`.
  - Fails closed with `ExecutionStatus::Limit` if distinct interned values exceed configured arena capacity (`u32::MAX` ceiling and memory budget).
- **Columnar / CSR Relation Representation (`CompactRelation`):**
  - Specialize hot arities `1..=4` as packed `Vec<[ValueId; K]>` (and generic flat `Vec<ValueId>` + stride `K` for `K > 4`).
  - Maintain sorted deduplicated runs with binary-search / merge-join / leapfrog-triejoin (Free Join) cursors over contiguous slices, eliminating `BTreeMap` pointer chasing and duplicate `FactColumnIndex` key copies.
  - For binary graph relations (`calls`, `imports`, `supports`), maintain CSR offsets `(offsets: Vec<u32>, targets: Vec<ValueId>)` built in `O(E)` for L1/L3-cache-resident semi-naive joins.
- **Compact Provenance Arena (`ProvenanceArena`):**
  - Store `EpistemicStatus` (`Accepted > Proposed > Rejected`) as a packed `u8` side-column parallel to tuples.
  - Store derivation supports (`max_supports_per_fact`) in a flat slab indexed by `u32` offset + length, avoiding per-tuple `BTreeSet` heap allocations.
  - When `max_supports_per_fact == 1` (reachability / blast-radius mode), skip `is_provenance_grew` delta re-queuing once an `Accepted` derivation exists.

## 2. Demand-Driven (Magic-Sets) Evaluation

When a query supplies bound constants on head predicates (e.g., `blast_radius(target = "X", ?Caller)` or `mneme_blast_radius`):

1. Perform a deterministic adornment analysis on the stratified rule set (`b` = bound, `f` = free), checking safety and negation stratification before rewriting.
2. Emit magic demand relations (`magic_<pred>_<adornment>`) seeded with the caller's bound constant(s).
3. Restrict recursive semi-naive frontier expansion to tuples matching the active magic set.
4. Preserve exact `complete` / `exhaustive` / `truncated` envelope flags: a demand-evaluated bound query reports `exhaustive: true` for the bound filter while charging work strictly to touched tuples.
5. Fall back cleanly to full evaluation for unbound queries or rules containing non-adornable stratified negation cycles.

## 3. Persistent Revision-Stamped Standing Views

Today, every CLI or cold MCP query spends `15–18 s` loading 135k records from SQLite into `BuildFacts`. Add an optional, rebuildable disk cache under `<workspace>/indexes/datalog-standing/`:

- **Cache key:** `(scope, revision_id, eligibility_generation, schema_version, rules_digest)`.
- **Format:** Immutable content-addressed file (BLAKE3 checksummed, zstd-compressed columnar segments + interner table), written atomically via temp-file + `fsync` + rename.
- **Incremental advance:** On a commit that does not advance `eligibility_generation`, apply the DBSP Z-set delta from `prev_revision -> head_revision` directly to the standing columnar relations and write the new revision checkpoint.
- **Erasure-barrier fence:** Any advance of `eligibility_generation` or scope key puncture immediately invalidates and unlinks stale standing-view files before any read is served; standing views never bypass `mneme-kernel` visibility checks.

## 4. Verification Strategy

- **Differential parity tests:** Randomized property tests comparing the legacy `Value`-based oracle against the interned columnar engine (with and without magic-sets adornment, stratified negation, epistemic semiring, Why-Not explanations, and DBSP IVM) asserting identical output rows, completeness flags, and provenance digests.
- **135k-record repository benchmark:** Run `mneme code index` on `OnixResearch/mneme`, verify exhaustive `blast_radius` matches independent BFS (`2,374,416` rows, `0` missing/extra), and record wall time and peak RSS in `docs/benchmarks.md`.
