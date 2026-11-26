# bao-tree-span-proofs Specification

## Purpose

Provide `O(log N)` BLAKE3 byte-range verification and `iroh-blobs`-compatible Merkle outboard integrity auditing for large Mneme blobs without mutating canonical bytes or `ContentDigest`.

## Requirements

### Requirement: `bao-tree` outboard storage and `O(log N)` BLAKE3 span proofs

`mneme-store` SHALL store optional/lazy `bao-tree` pre-order outboards (`BlockSize(4)` = 16 KiB chunk groups, `<0.4%` overhead) alongside BLAKE3 blobs `>= 64 KiB` without mutating canonical blob bytes or `ContentDigest`, expose read-only `verify_span_range(root, digest, range)` that seeks and verifies only covering chunk groups (falling back cleanly for small BLAKE3 blobs and legacy SHA-256 blobs), and audit present outboards in `mneme workspace verify`.

#### Scenario: Multi-MiB range verification succeeds without reading unrelated chunks

- **WHEN** a multi-MiB BLAKE3 blob is staged with its `.obao4` outboard and `verify_span_range` is called on a byte span
- **THEN** only the covering 16 KiB chunk group(s) and `O(log N)` ancestor hashes are read and verified against the BLAKE3 root digest, succeeding even when bytes outside the covering chunk groups are untouched or uninspected.

#### Scenario: 1-byte corruption in range or outboard fails closed

- **WHEN** 1 byte inside the queried range or inside the `.obao4` outboard is modified or truncated
- **THEN** `verify_span_range` and `mneme workspace verify` fail closed with explicit diagnostics (`CorruptBlob` / `corrupt-outboard`) and never fall back to an unverified read.

#### Scenario: Legacy SHA-256 and small BLAKE3 blobs fall back cleanly

- **WHEN** `verify_span_range` is called on a `< 64 KiB` BLAKE3 blob or a `Sha256` blob without an outboard
- **THEN** it verifies the blob using its recorded algorithm and returns the exact verified byte range.

#### Scenario: Present outboards are verified and deterministically rebuildable

- **WHEN** a `.obao4` outboard is removed or corrupted and `rebuild_outboard` runs against an intact canonical blob
- **THEN** `rebuild_outboard` deterministically reproduces the byte-for-byte identical `.obao4` file and `mneme workspace verify` passes.
