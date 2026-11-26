# Design: Atomic batch document import and streaming file-path source blobs

## Batch Document Import (`mneme document import-batch`)

`mneme document import-batch` accepts one or more relative paths or glob
patterns (`*`, `?`, `**`) under `<ROOT>/working/`. Patterns without wildcard
characters are passed through as literal relative paths; wildcard patterns scan
regular files under `<ROOT>/working/` without following symlinks and fail closed
if a glob matches nothing. The deduplicated, sorted list is committed in a
single `mneme_doc::BatchImportRequest` via
`mneme_doc::Documents::import_working_files`, preserving atomic validation and
idempotency-key replay.

## Streaming `filePath` Source Blobs

In `mneme-store`, `SourceBlobDraft` gains `file: Option<SourceFile>` and
`SourceBlobDraft::from_file(path, media_type)`, which validates that `path` is
a regular file and computes its canonical `ContentDigest` and byte length in a
single 64 KiB streaming pass via `ContentDigest::of_source_reader`. During
commit staging, `payload::stage_file` streams `path` into a staging temporary
file while recomputing SHA-256 and byte length, refusing any file whose contents
changed since measurement.

In `mneme-cli`, `BlobDocument` accepts optional `bytes` and `filePath` fields
and rejects any entry where both or neither are supplied. Existing v1 command
documents with inline `bytes` continue to parse and commit identically.
