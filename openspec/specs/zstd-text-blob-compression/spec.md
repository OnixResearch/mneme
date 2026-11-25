# Zstd text blob compression

## Purpose

Transparently compress compressible `source-bytes` blobs on disk with `zstd` while preserving uncompressed SHA-256 content identity, legacy uncompressed compatibility, and fail-closed verification.

## Requirements

### Requirement: Transparent zstd compression preserves uncompressed content identity

When `BlobCompression::Zstd` is enabled on a workspace, `mneme-store` SHALL
compress eligible `source-bytes` blobs (`text/*`, `application/json`,
`application/xml`, `+json`, `+xml`) on disk while keeping `ContentDigest`
and `blobs.byte_length` equal to the uncompressed raw bytes.

#### Scenario: Text blob stored compressed and read back byte-identical

- **WHEN** a `text/asciidoc` source blob is committed with `BlobCompression::Zstd` enabled
- **THEN** the blob file on disk is zstd-compressed and smaller than the raw bytes, `payload::read` returns byte-identical uncompressed bytes, and the record digest matches an uncompressed commit

#### Scenario: Binary or already-compressed blob stored uncompressed

- **WHEN** an `application/pdf`, `application/epub+zip`, `image/png`, or `image/jpeg` source blob is committed with `BlobCompression::Zstd` enabled
- **THEN** the blob file on disk is stored uncompressed and reads back byte-identical

### Requirement: Legacy compatibility and fail-closed verification

`mneme-store` SHALL read legacy uncompressed blobs without migration and SHALL
fail closed with `Failure::CorruptBlob` when a compressed blob is truncated,
has a tampered uncompressed length, or fails SHA-256 verification.

#### Scenario: Legacy uncompressed blob reads cleanly

- **WHEN** an existing uncompressed blob is read after `BlobCompression::Zstd` is enabled
- **THEN** `payload::read` returns the exact uncompressed bytes without requiring migration

#### Scenario: Corrupted compressed blob fails closed

- **WHEN** a zstd-compressed blob on disk has flipped payload bytes, is truncated, or has a tampered header length
- **THEN** `payload::read` returns `Failure::CorruptBlob`
