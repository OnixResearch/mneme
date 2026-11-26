## Context

Building on `add-iroh-p2p-sync`, Mneme's SQLite ledger, parent-revision chain, idempotency keys, and `verify_workspace` scrub remain the sole source of truth.

## Decisions

1. **Order-independent BLAKE3 range fingerprints**: `RbsrSet` stores sorted, deduplicated 33-byte `RbsrKey` values tagged by `RbsrItemKind::Revision` (`record_id || revision_id`) or `RbsrItemKind::Blob` (`ContentDigest` bytes) with prefix sums over 256-bit modular addition of domain-separated BLAKE3 element hashes, committed with `(count, sum)` via BLAKE3. Range fingerprints evaluate in $O(\log N)$ time.
2. **Bounded iterative protocol**: `RbsrSession` and `RbsrSet::evaluate_request` partition differing ranges with binary splitting down to `RBSR_LEAF_THRESHOLD` (8 items), enforcing `MAX_RBSR_DEPTH = 48`, `MAX_RBSR_ROUNDS = 1024`, `MAX_RBSR_RANGES_PER_FRAME = 64`, `MAX_RBSR_ITEMS_PER_LEAF = 32`, and `MAX_RBSR_FRAME_BYTES = 256 KiB`.
3. **Fail-closed validation**: Both initiator and responder reject `lower >= upper`, out-of-order or overlapping ranges, invalid key tags, non-monotonic split pivots, depth limit violations, unsorted/duplicate/out-of-bounds leaf items, stale `snapshot_revision`, and unauthorized scopes.
4. **Delta ingest without $O(N)$ archive transfer**: When the destination workspace already exists (`sequence > 0`), `pull_scope` reconciles via RBSR over `/mneme/sync/1`, detects any conflicting local-only revisions fail-closed before fetching blobs, requests only missing revision metadata and `BlobDigestRef`s via `FetchDeltaMetadata`, fetches only missing blobs via `iroh-blobs`, and ingests through `portability::ingest_delta` + `verify_workspace(VerifyMode::Full)`. Brand-new destinations (`sequence == 0`) continue using `portability::restore` from the portable bundle.
