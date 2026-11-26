# batch-import-and-streaming-blobs Specification

## Purpose

Support atomic multi-file CLI batch document import (`mneme document import-batch`) and constant-memory streaming `filePath` source blobs in `mneme.workspace-command` v1.

## Requirements

### Requirement: Atomic CLI batch document import

`mneme document import-batch` SHALL expand literal paths and globs relative to `<ROOT>/working/` and commit all validated documents in one workspace revision with idempotent replay. One invalid document or unmatched glob SHALL refuse the entire batch without committing.

#### Scenario: 500-file batch commits atomically and replays idempotently

- **WHEN** `mneme document import-batch` is invoked with a glob matching 500 valid `.adoc` working files and an `--idempotency-key`
- **THEN** all 500 documents commit in a single workspace revision (`sequence` advances by 1), and repeating the identical command with the same key replays that revision without advancing `sequence`

### Requirement: Streaming filePath source blobs in workspace commands

`BlobDocument` in `mneme.workspace-command` v1 SHALL accept either inline base64 `bytes` or a local `filePath`, never both and never neither. A `filePath` source blob SHALL stream into `blobs/sha256` with constant memory and produce the exact same canonical SHA-256 digest as inline `bytes`, while existing inline `bytes` v1 commands remain backward-compatible.

#### Scenario: Large filePath blob commits with inline-equivalent digest and mutual exclusion is enforced

- **WHEN** a `mneme.workspace-command` v1 document supplies a 20+ MB `filePath` in `sourceBlobs`
- **THEN** `mneme workspace commit` streams the file into `blobs/sha256` with the identical canonical SHA-256 digest as inline bytes, and commands supplying both `bytes` and `filePath` or neither are refused
