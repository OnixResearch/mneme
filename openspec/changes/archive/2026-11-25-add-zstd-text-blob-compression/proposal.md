# Transparent zstd compression for text/* source-bytes blobs

## Why

In a web and paper archive vault, `source-bytes` blobs (`text/html`, `text/asciidoc`, `text/markdown`, `application/json`, `application/xml`) account for a large fraction of on-disk storage and compress well with `zstd`. Compressing them transparently on disk reduces storage footprint without altering canonical SHA-256 content identities, record digests, or manifest digests.

## What Changes

- Add `BlobCompression` (`None` default, `Zstd` opt-in) to `mneme-store::Workspace` (`blob_compression`, `set_blob_compression`, `with_blob_compression`).
- When `BlobCompression::Zstd` is enabled, `mneme-store` transparently compresses compressible `source-bytes` blobs (`text/*`, `application/json`, `application/xml`, `+json`, `+xml`) on disk using a self-describing 16-byte `MNZSTD01` frame header (8-byte magic + 8-byte little-endian uncompressed length) followed by the zstd stream.
- Skip compression for already-compressed or binary media types (`application/pdf`, `application/epub+zip`, `image/png`, `image/jpeg`, etc.).
- Preserve canonical content identity: `ContentDigest` and SQLite `blobs.byte_length` remain the uncompressed raw bytes (`raw-bytes-v1`, `source-bytes`), so records, manifests, and signed exchanges are unaffected.
- Maintain full backward compatibility for legacy uncompressed blobs without migration, and fail closed (`Failure::CorruptBlob`) on truncated, corrupted, or digest-mismatched compressed payloads.

## Capabilities

### New Capabilities

- `zstd-text-blob-compression`: optional transparent on-disk `zstd` compression for compressible `source-bytes` blobs with uncompressed SHA-256 identity preservation and fail-closed verification.

### Modified Capabilities

None. Existing workspace storage, manifest, and exchange baselines remain unchanged.

## Dependencies

- `add-canonical-workspace`: immutable content-addressed blob storage and ledger commits.

## Impact and State

Engine `mneme-store` implements transparent compression/decompression, `Workspace` configuration, and unit/integration tests. Application `mneme` pins the updated engine revision.
