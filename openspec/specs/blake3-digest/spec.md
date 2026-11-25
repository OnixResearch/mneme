# blake3-digest Specification

## Purpose
Default `ContentDigest` and immutable blob storage to BLAKE3 while preserving full read, query, verification, and commit compatibility for existing SHA-256 and mixed-algorithm workspaces.

## Requirements

### Requirement: Algorithm-tagged BLAKE3 default with SHA-256 compatibility

New workspace commits, source blobs, record envelopes, and manifests SHALL default to `HashAlgorithm::Blake3` (`blobs/blake3/<ab>/<hex>`), while existing `HashAlgorithm::Sha256` workspaces and mixed-algorithm workspaces MUST remain readable, queryable, verifiable, and extensible with new BLAKE3 commits without rewriting historical digests.

#### Scenario: New workspace defaults to BLAKE3

- **WHEN** a new workspace is created and a record with source bytes is committed
- **THEN** the blobs are stored under `blobs/blake3/...`, `blobs.algorithm` is `blake3`, and `revisions.manifest_algorithm` is `blake3`.

#### Scenario: Legacy SHA-256 workspace opens, verifies, and accepts BLAKE3 commits

- **GIVEN** an existing workspace containing SHA-256 records, `blobs/sha256/...` files, and SHA-256 manifest digests
- **WHEN** the workspace is verified read-only, opened, read, and extended with a new BLAKE3 commit
- **THEN** all legacy SHA-256 records remain readable and verifiable, the new commit writes BLAKE3 digests, and mixed-algorithm verification passes while detecting corruption in either algorithm.
