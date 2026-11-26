# Add read-only workspace integrity verification (`mneme workspace verify`)

## Why

Vaults accumulate hundreds of megabytes of content-addressed blobs across records and retained sources. Users need a fast, read-only, deterministic scrub command (`mneme workspace verify <ROOT> [--quick]`) to detect blob bit-rot, truncation, missing files, dangling references, or revision/manifest chain corruption without contending with active writers.

## What Changes

- `mneme-store::verify_workspace(root, mode)` opens the SQLite ledger read-only inside one deferred read transaction without taking the commit lock, migrating, or running recovery.
- Full mode verifies every `blobs` row exists on disk with matching byte length and streaming re-computed digest (dispatched on the recorded `HashAlgorithm`), checks record and active unpruned source-revision references, verifies the revision parent chain and reconstructed manifest digests from genesis to head, and reports orphan files/rows without failing the scrub.
- `--quick` mode verifies blob existence and byte length without reading or hashing blob bytes.
- `mneme workspace verify <ROOT> [--quick]` prints a JSON summary and exits non-zero on any integrity failure with the exact affected digest, record IDs, revision/sequence, and path hints.

## Capabilities

### New Capabilities

- `workspace-verify`: read-only end-to-end physical integrity scrub for Mneme workspaces.

### Modified Capabilities

None. Builds on `add-canonical-workspace` and `add-retention-and-retraction`.
