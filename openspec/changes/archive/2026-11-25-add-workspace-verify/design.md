# Design: Read-Only Workspace Integrity Scrub

## Context

`mneme-store` already provides `payload::verify` and `Failure::Integrity` / `MissingBlob` / `CorruptBlob`, but opening `Workspace::open` runs migrations and takes write-capable SQLite connections. An offline integrity scrub must be strictly read-only and never block or contend with concurrent writers.

## Decisions

1. **Read-only SQLite snapshot**: `verify_workspace` opens `ledger.sqlite3` with `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX` and runs all queries inside one `Deferred` read transaction, observing one consistent ledger snapshot without acquiring `workspace.lock`.
2. **Algorithm-dispatched streaming hash**: `VerifyMode::Full` streams each blob file in 64 KiB chunks through a `Hasher` dispatched on `mneme_core::HashAlgorithm` (supporting future algorithms such as BLAKE3 without changing the scrub contract). `VerifyMode::Quick` checks metadata existence and `byte_length` only.
3. **Reference and chain checks**:
   - Every `records` row's `full_digest` must exist in `blobs`.
   - Every active, unpruned, non-forgotten `source-revision` at head must have its `retained_source_digest` present in `blobs` (emitting `dangling-source-blob` if absent).
   - `revisions` must form a contiguous sequence from `0` (no parent) to head with matching `parent_revision_id`, valid `revision_blob_changes` entries, and matching reconstructed `Manifest::digest()`.
   - Unreferenced `blobs` rows and `blobs/` files without ledger rows are reported under `orphans` without failing the scrub.
