## 1. Define operation and policy contracts

- [x] 1.1 Assess relevant memory-ir policy/retention/store and schema/content-identity contracts under [docs/reuse.md](../../../../docs/reuse.md); verify an explicit comparison records semantic gaps, license boundaries, and a reuse/adapter/independent decision without assuming compatibility.
- [x] 1.2 Define versioned operation selectors, retention policy, impact plan, suppression entry, and per-location result records; verify fixtures distinguish expiry, retraction, content pruning, and forget and reject ambiguous or unauthorized selectors.
- [x] 1.3 Implement scoped impact planning over source identity, evidence ancestry, alternative derivations, and managed storage references; verify a mixed-support fixture retains an independent proof while identifying copied summaries and excludes unauthorized details.

## 2. Enforce withdrawal and cleanup

- [x] 2.1 Commit lifecycle changes, suppression entries, and the eligibility generation atomically through the coordinator; verify a crash cannot expose a withdrawn record with an uncommitted barrier or claim a barrier for a failed command.
- [x] 2.2 Add current eligibility checks to direct reads, historical reads, cache/projection access, in-flight output, and derived commits; verify a barrier committed during a query prevents its withdrawn content from being returned or persisted.
- [x] 2.3 Implement proof invalidation and dependent-copy suppression with policy-specific pruning behavior; verify retraction does not assert an opposite, one withdrawn premise invalidates its whole proof, and content pruning retains only explicitly permitted claims with unavailable-source explanations.
- [x] 2.4 Register and implement cleanup for managed blobs, source files, staging, temporary exports, and SQLite payload storage; verify each registered location is checked and a shared blob cannot be reported erased while an untargeted permitted reference retains it.
- [x] 2.5 Persist idempotent per-location job progress and failure outcomes; verify interruption/restart, repeated command keys, partial failures, and cancellation all preserve the barrier and converge without recreating payloads.

## 3. Prevent resurrection and verify outcomes

- [x] 3.1 Enforce suppression during import, replay, rebuild, stale-worker commit, and supported restore; verify an old snapshot or pending source publication cannot resurrect a forgotten record and missing restore suppression state blocks publication.
- [x] 3.2 Define retention participation contracts for future indexes, summaries, caches, vectors, and backups; verify a simulated adapter cannot be enabled without registered invalidation, purge, generation checks, and a storage inventory entry.
- [x] 3.3 Expose safe plan/progress/completion results and minimal audit records; verify logical withdrawal, managed physical cleanup, shared-byte retention, and unavailable external copies remain distinct and no forgotten quotation appears in diagnostics or audit output.
