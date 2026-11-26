# rbsr-sync Specification

## Purpose
Logarithmic $O(\Delta \log N)$ Range-Based Set Reconciliation (RBSR, Aljoscha Meyer arXiv:2212.13567) over `/mneme/sync/1` and incremental delta blob/revision ingest for `mneme-sync` and `mneme-store`.

## Requirements

### Requirement: Bounded deterministic Range-Based Set Reconciliation over /mneme/sync/1

`mneme-sync` SHALL implement deterministic Range-Based Set Reconciliation (RBSR) over sorted `(record_id, revision_id)` and `blob_digest` keys using cryptographic BLAKE3 range fingerprints, bounded recursion depth (`MAX_RBSR_DEPTH`), bounded frame sizes (`MAX_RBSR_FRAME_BYTES`), and fail-closed validation of range ordering, split partitions, and leaf items over `/mneme/sync/1`.

#### Scenario: Two 1,000+ item vaults differing by five items reconcile in logarithmic rounds

- **GIVEN** two mutually allowlisted peers sharing 1,000 committed `SourceRevision` records and BLAKE3 blobs where peer A adds 5 new items
- **WHEN** peer B runs `pull_scope` against peer A
- **THEN** `/mneme/sync/1` isolates the exact 5 missing revisions and 5 missing blobs in logarithmic rounds with control bytes strictly proportional to the symmetric difference and far below full-list exchange, `iroh-blobs` fetches only the 5 missing blobs, and `verify_workspace(VerifyMode::Full)` passes.

#### Scenario: Empty diff and disjoint sets reconcile within bounds and malformed ranges fail closed

- **GIVEN** identical, disjoint, or adversarially malformed RBSR range requests or responses
- **WHEN** peers reconcile or receive out-of-order, overlapping, unsorted, duplicate, out-of-bounds, stale-snapshot, or depth-exceeding ranges
- **THEN** identical sets reconcile in one round with zero blobs fetched, disjoint sets reconcile completely within bounded frame sizes (failing closed on conflicting histories), and malformed frames are refused fail-closed without mutating local state.

### Requirement: Incremental delta ingest preserves Mneme ledger and verification invariants

Receiving peers with existing workspaces SHALL ingest RBSR-isolated deltas through `mneme_store::portability::ingest_delta` (validating schema, history prefixes, idempotent commit batches, and BLAKE3 blob digests) followed by `verify_workspace(VerifyMode::Full)`.

#### Scenario: Incremental CLI pull updates workspace and passes verify

- **GIVEN** two allowlisted peers synchronized at an initial revision via `mneme sync pull`
- **WHEN** peer A commits a follow-up source revision and peer B runs `mneme sync pull`
- **THEN** `mneme sync pull` reports `disposition: "updated"`, `blobsFetched: 1`, `rbsrRounds >= 1`, and `verifyHealthy: true`, and `mneme workspace verify` succeeds.
