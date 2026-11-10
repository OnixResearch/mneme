# Tasks

## 1. Define and evaluate the adapter contract

- [ ] 1.1 Define context, coverage, freshness, limits, and result types; verify serialization fixtures distinguish a complete empty relation from an incomplete or truncated result.
- [ ] 1.2 Assess memory-ir query/policy/image reuse and licensing boundaries before overlapping policy implementation; verify a written mapping covers revision/epoch and completeness semantics without assuming imports or compatibility.
- [ ] 1.3 Evaluate Rust-compatible Datalog candidates such as Cozo against snapshot loading, cancellation, bounded recursion, provenance, and deletion fixtures; use Lion's computed-body recursion, one-proof explanation and typed-value cases as reference fixtures, then record the selected Rust profile and excluded features without assuming engine termination or adding a JavaScript runtime.

## 2. Build coherent scoped projections

- [ ] 2.1 Implement authorized snapshot projection and full-context cache keys; verify excluded-scope facts cannot affect joins, counts, paths, or negative results.
- [ ] 2.2 Implement private full rebuild and coordinator publication with barrier rechecks; inject build failure and source erasure to verify no mixed or invalid build is published.
- [ ] 2.3 Implement versioned rule validation and declared source extents; verify unsafe variables, forbidden built-ins, non-stratified negation, and schema mismatches are rejected before evaluation.

## 3. Enforce query and explanation semantics

- [ ] 3.1 Implement resource bounds, cancellation, and execution status; verify runaway recursion, memory/work limits, and row caps preserve host responsiveness and never return a successful exhaustive empty result.
- [ ] 3.2 Implement completeness barriers for supported negation and aggregates; verify partial lower strata, top-k inputs, and unknown coverage cannot produce absence-based conclusions.
- [ ] 3.3 Implement conditional derivation records and budgeted explanations; verify all premises of each emitted proof are present, ancestry is deduplicated, and truncated explanations are labeled.

## 4. Verify revision and engine boundaries

- [ ] 4.1 Implement rule/retraction/retention invalidation and recomputation; verify independent support survives one retraction, last-support removal removes the result, source-byte pruning labels unavailable evidence, and explicit forget blocks replay.
- [ ] 4.2 Verify explicit stale-serving behavior and reject Prolog callbacks or transient cross-engine facts; exercise all capability scenarios through the adapter boundary before enabling the profile.
