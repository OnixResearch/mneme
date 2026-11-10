# 1. Commit contract

- [x] 1.1 Assess relevant memory-ir/store and content-identity contracts under [docs/reuse.md](../../../../docs/reuse.md); verify documented gaps, license boundaries, and the chosen reuse-or-separate approach before implementing overlapping kernels.
- [x] 1.2 Implement immutable manifests, record revisions, and exact source/blob references; verify reads return one complete revision and missing/corrupt retained blobs produce explicit errors.
- [x] 1.3 Implement serialized command validation with base-revision compare-and-swap; verify concurrent commands from the same base yield one commit and one conflict without partial records.
- [x] 1.4 Implement scoped idempotency keys and durable outcomes; verify identical retries return the original revision and different payloads using the same key are rejected.

# 2. Files and recovery

- [x] 2.1 Implement durable blob staging and file-publication intents; verify a command reports commitment and publication state separately.
- [x] 2.2 Implement startup recovery for pre-commit orphans and post-commit publication intents; verify fault injection at each persistence boundary never exposes a partial manifest or duplicates a command.
- [x] 2.3 Add expected-hash checks before working-file replacement; verify a manual edit during pending publication is preserved and reported as divergence.
- [x] 2.4 Add external-edit import candidates and binding validation; verify malformed files, duplicate entity bindings, and stale candidates leave the last-known-good snapshot intact.

# 3. Reader and consumer boundaries

- [x] 3.1 Expose pinned snapshot reads and versioned projection registration; verify incompatible index revisions are rejected or explicitly bypassed, including a workspace with no indexes.
- [x] 3.2 Integrate current authorization/erasure generation checks before response and background commit; verify a newer barrier prevents an affected historical read or stale job from publishing data.
- [x] 3.3 Verify metadata-only updates preserve exact AsciiDoc body bytes; use fixtures with noncanonical whitespace, comments, includes, and external editor changes.
