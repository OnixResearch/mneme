# FastCDC chunking and content-addressed Zstd dictionaries

## Why

Standalone per-blob Zstd compression (`#92`) reduces storage for medium and large text blobs, but small structured Preserves records (200 B–4 KiB) achieve modest standalone compression without a shared dictionary, and a 1-line edit to a multi-MiB `.adoc` document stores a second full copy on disk. Adding opt-in content-addressed Zstd dictionaries and deterministic Gear-hash FastCDC chunking (Xia et al., USENIX ATC 2016) addresses both without altering canonical SHA-256 content identity or ledger semantics.

## What Changes

- Add content-addressed Zstd dictionary training, staging (`blobs/dicts/<shard>/<hex>`), and `MNZSTD02` framing (48-byte header carrying uncompressed length and 32-byte dictionary digest) via `BlobCompression::ZstdDictionary { dictionary }` and `Workspace::stage_zstd_dictionary`.
- Extend `payload::is_compressible_media_type` to include `application/preserves`, `application/x-preserves`, and `*+preserves`.
- Add deterministic Gear-hash normalized FastCDC chunking (`FastCdcConfig`, `BlobChunking::FastCdc`, default 16 KiB–64 KiB chunks with 32 KiB normal target and 128 KiB threshold) storing content-addressed chunks under `blobs/chunks/<shard>/<hex>` and deterministic `MNCDC01\0` chunk manifests at `blobs/sha256/<shard>/<hex>`.
- Preserve exact canonical uncompressed `ContentDigest`, `blobs.byte_length`, `payload::verify`, `payload::read_range`, `Workspace::recover()`, and full backward compatibility with raw and `MNZSTD01` blobs, while failing closed (`MissingBlob` / `CorruptBlob`) on any missing or corrupted chunk, manifest, or dictionary.

## Capabilities

### New Capabilities

- `fastcdc-zstd-dictionary-storage`: optional content-addressed Zstd dictionary compression (`MNZSTD02`) and Gear-hash FastCDC chunked blob storage (`MNCDC01`) with uncompressed SHA-256 identity preservation and fail-closed verification.

### Modified Capabilities

None. Existing workspace storage, `MNZSTD01`, manifest, and exchange baselines remain unchanged.

## Dependencies

- `add-canonical-workspace`: immutable content-addressed blob storage and ledger commits.
- `add-zstd-text-blob-compression`: `MNZSTD01` transparent zstd framing and `BlobCompression`.

## Impact and State

Engine `mneme-store` implements `chunking.rs`, `MNZSTD02` dictionary compression, `MNCDC01` chunk manifests, `Workspace` policy methods, and unit/integration tests. Application `mneme` pins the updated engine revision across all five lock/manifest files.
