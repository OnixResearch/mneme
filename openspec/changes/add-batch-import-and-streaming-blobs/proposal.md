# Add atomic batch document import and streaming file-path source blobs

## Why

Backfilling hundreds of notes and multi-megabyte source blobs through the CLI
currently hits two bottlenecks (OnixResearch/mneme#90):

1. `mneme document import` commits one working file per workspace revision,
   turning a 500-note import into 500 sequential commits.
2. `mneme workspace commit` requires every `sourceBlob` to carry base64-encoded
   inline `bytes` inside a single JSON command document, forcing manual
   chunking and large in-memory JSON strings for multi-megabyte PDFs and media.

## What Changes

- Add `mneme document import-batch <ROOT> --scope <SCOPE> --actor <ACTOR> --idempotency-key <KEY> <PATH_OR_GLOB>...`
  to expand literal paths and globs (`*`, `?`, `**`) under `<ROOT>/working` and
  commit all validated documents atomically in a single workspace revision via
  `mneme_doc::Documents::import_working_files`, with idempotent replay.
- Extend `BlobDocument` in `mneme.workspace-command` v1 to accept either inline
  `bytes` (base64) or a local `filePath` (mutually exclusive), while keeping
  existing inline `bytes` v1 commands 100% backward-compatible.
- Add `ContentDigest::of_source_reader`, `SourceBlobDraft::from_file`, and
  `payload::stage_file` in `mneme-core` / `mneme-store` so `filePath` source
  blobs stream directly into `blobs/sha256` with constant memory and the exact
  same canonical SHA-256 digest as inline bytes.

## Capabilities

### New Capabilities

- `batch-import-and-streaming-blobs`: atomic multi-file CLI batch import
  (`import-batch`) and streaming `filePath` source blobs in
  `mneme.workspace-command`.

### Modified Capabilities

None. Existing single-file `document import` and inline `bytes`
`mneme.workspace-command` v1 documents remain unchanged.

## Dependencies

- `add-asciidoc-documents`: single-document import and `BatchImportRequest`.

## Impact

- `mneme-core`: `mneme-core/src/hashing.rs`, `mneme-store/src/requests.rs`,
  `mneme-store/src/payload.rs`, `mneme-store/src/coordinator/{commit,validation}.rs`.
  No kernel rule changes.
- `mneme`: `crates/mneme-cli/src/{main,documentcmd,workspacecmd}.rs` and
  `crates/mneme-cli/tests/cli.rs`.
