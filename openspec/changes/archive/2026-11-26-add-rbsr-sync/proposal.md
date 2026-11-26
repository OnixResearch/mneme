# Change: Add Range-Based Set Reconciliation (RBSR) for O(Δ log N) Iroh vault sync

## Why

In `add-iroh-p2p-sync`, `GetVaultHead` returned the full list of source blobs in `VaultSnapshotInfo` and `pull_scope` transferred the full portable archive and all source blobs on updates, scaling linearly with total vault size $N$. Once vaults accumulate tens of thousands of blobs and revisions, anti-entropy must scale with the symmetric difference $\Delta$ rather than $N$.

## What Changes

- Implement deterministic Range-Based Set Reconciliation (RBSR, Aljoscha Meyer arXiv:2212.13567) in `crates/mneme-sync/src/rbsr/mod.rs` over sorted `(record_id, revision_id)` and `blob_digest` keys using 256-bit modular-addition BLAKE3 range fingerprints, binary range splitting, bounded depth/rounds/frame sizes, and fail-closed range validation.
- Integrate `RbsrReconcile` and `FetchDeltaMetadata` into `/mneme/sync/1` while keeping `GetVaultHead` $O(1)$ (omitting full $N$-blob lists on the wire), preserving deny-by-default Ed25519 allowlist enforcement and scope authorization.
- Add `mneme_store::portability::ingest_delta` (plus `read_archive_manifest`) so existing workspaces isolate missing revisions and blobs via RBSR, fetch only missing BLAKE3 blobs over `iroh-blobs`, ingest batches through `Workspace::commit`, and pass `verify_workspace(VerifyMode::Full)`.
- Surface RBSR transfer telemetry (`rbsrRounds`, `rbsrBytesSent`, `rbsrBytesReceived`, `blobsFetched`, `blobBytesFetched`) in `mneme sync pull` JSON output and add subprocess + 1,000+ item integration tests.

## Capabilities

### New Capabilities

- `rbsr-sync`: Logarithmic $O(\Delta \log N)$ Range-Based Set Reconciliation over `/mneme/sync/1` and incremental delta blob/revision ingest.

### Modified Capabilities

None. Builds on `add-iroh-p2p-sync`.

## Impact

- Affected specs: `rbsr-sync`
- Affected crates: `mneme-store`, `mneme-sync` (in `mneme-core`), `mneme-cli` (in `mneme`)
- Kernel invariance: `mneme-kernel` and `proofs/kernel` remain untouched.
