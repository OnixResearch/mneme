# FastCDC chunking and content-addressed Zstd dictionaries

## Purpose

Provide opt-in content-addressed Zstd dictionaries (`MNZSTD02`) for small `text/*` and Preserves payloads and opt-in deterministic Gear-hash FastCDC chunked blob storage (`MNCDC01`) for large documents while preserving canonical uncompressed `ContentDigest`, `byte_length`, legacy compatibility, and fail-closed verification.

## Requirements

### Requirement: Content-addressed Zstd dictionary compression preserves identity and fails closed

When `BlobCompression::ZstdDictionary { dictionary }` is configured, `mneme-store` SHALL compress eligible `text/*` and Preserves payloads using the immutable content-addressed dictionary under `blobs/dicts/` with an `MNZSTD02` frame header carrying the dictionary digest, preserving uncompressed `ContentDigest` and `byte_length`, maintaining compatibility with raw and `MNZSTD01` blobs, and failing closed when the dictionary is missing or corrupted.

#### Scenario: Small Preserves payloads shrink with pinned Zstd dictionary and round-trip

- **WHEN** a Zstd dictionary is trained and staged via `stage_zstd_dictionary` and small `application/preserves` payloads are committed with `BlobCompression::ZstdDictionary`
- **THEN** the on-disk `MNZSTD02` blob is smaller than both the raw bytes and standalone `MNZSTD01` compression, deterministic across workspaces, and `payload::read` / `payload::verify` return byte-identical uncompressed bytes

#### Scenario: Missing or corrupt Zstd dictionary fails closed

- **WHEN** the dictionary file referenced by an `MNZSTD02` blob is missing or has corrupted bytes on disk
- **THEN** `payload::read` and `payload::verify` fail closed with `Failure::MissingBlob` or `Failure::CorruptBlob`

### Requirement: FastCDC chunking deduplicates large blobs while preserving canonical digests

When `BlobChunking::FastCdc` is enabled on a workspace, `mneme-store` SHALL split blobs at or above `min_blob_bytes` using deterministic Gear-hash normalized FastCDC (`16 KiB`–`64 KiB` chunks by default), store deduplicated content-addressed chunks plus an `MNCDC01` manifest, preserve the exact uncompressed `ContentDigest` and `byte_length`, and fail closed on any missing or corrupt chunk or manifest.

#### Scenario: One-line edit of a multi-MiB document deduplicates unchanged chunks

- **WHEN** a multi-MiB `text/asciidoc` document and a 1-line revision of that document are committed with `BlobChunking::FastCdc` enabled
- **THEN** unchanged chunks are deduplicated on disk, `ContentDigest` and record digests match an unchunked commit identically, and `payload::verify` and `Workspace::recover` succeed

#### Scenario: Missing or corrupt chunk fails closed

- **WHEN** a FastCDC chunk referenced by an `MNCDC01` manifest is deleted or corrupted on disk
- **THEN** `payload::read` and `payload::verify` fail closed with `Failure::MissingBlob` or `Failure::CorruptBlob`
