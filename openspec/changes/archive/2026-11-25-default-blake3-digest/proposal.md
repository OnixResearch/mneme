# Change: Default `ContentDigest` and blob store to BLAKE3

## Why

`ContentDigest` already carries an explicit `HashAlgorithm` tag (`digest(algorithm, profile, boundary, bytes)`), and sibling OnixResearch crates standardize on BLAKE3 (`iroh-blobs` / Bao verified streaming). Defaulting new writes (`source-bytes`, `full-record`, `payload`, `manifestDigest`) to `HashAlgorithm::Blake3` (`blobs/blake3/<ab>/<hex>`) removes the need for a `sha256 <-> blake3` translation table in `mneme-remote` (#101) and speeds up hashing/verification (#95) while preserving 100% read/verify/query compatibility for existing SHA-256 vaults.

## What Changes

- Add `HashAlgorithm::Blake3` (symbol `"blake3"`) and make `HashAlgorithm::Blake3` the default for `ContentDigest::of_full_record`, `ContentDigest::of_payload`, `ContentDigest::of_source_bytes`, `FullRecordDigestScratch::digest`, and `Manifest::digest`.
- Add `StreamingHasher` in `mneme_core::hashing` and algorithm-aware `*_with` helpers (`of_full_record_with`, `of_payload_with`, `of_source_bytes_with`, `full_digest_with`, `payload_digest_with`, `Manifest::digest_with`).
- Update `mneme-store` (`payload`, `commit`, `history`, `publishing`, `recovery`, `sweep`, `verify`) and `mneme-memory` (`exchange/transfers`) to dispatch on the recorded `algorithm` (`blobs.algorithm`, `revisions.manifest_algorithm` with additive nullable migration defaulting legacy rows to `sha256`).
- Update `mneme-cli` and `mneme-eval` raw digest parsing and tests for BLAKE3 defaults.

## Capabilities

### New Capabilities

- `blake3-digest`: BLAKE3 default `ContentDigest` and `blobs/blake3/` storage with SHA-256 and mixed-algorithm compatibility.

### Modified Capabilities

None. Builds on `add-workspace-verify`.

## Impact

- Affected specs: `blake3-digest`
- Affected crates: `mneme-core`, `mneme-store`, `mneme-memory`, `mneme-cli`, `mneme-eval`
- Backward compatibility: Zero breaking migration; existing `blobs/sha256/...` vaults open, read, query, verify, and accept new BLAKE3 commits without rewriting historical digests.
