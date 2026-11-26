# Change: `bao-tree` outboard Merkle trees for `O(log N)` BLAKE3 span proofs

## Why

With BLAKE3 as Mneme's default `ContentDigest`, large immutable blobs (PDFs, long AsciiDoc papers, audio/media captures) still required reading and hashing the entire file when verifying a single cited `SourceSpan`. Adding `bao-tree` outboard Merkle trees (16 KiB chunk groups, `<0.4%` overhead, wire-compatible with `iroh-blobs` verified streaming) enables `O(log N)` byte-range verification without mutating canonical blob bytes or `ContentDigest`.

## What Changes

- Store optional/lazy `bao-tree` pre-order outboard sidecars (`blobs/blake3/<ab>/<hex>.obao4`, 16 KiB chunk groups `BlockSize(4)`) alongside large BLAKE3 blobs (`>= 64 KiB`) in `mneme-store`, removing companion outboards when canonical blobs are purged or swept.
- Expose read-only `mneme_store::verify_span_range(root, digest, range)` (and `Workspace::verify_span_range`) to seek and verify only covering chunk groups against the BLAKE3 root digest, falling back cleanly to streaming verification for small BLAKE3 blobs and legacy SHA-256 blobs while failing closed on any range or outboard corruption.
- Wire `mneme-memory` evidence validation and explanation (`validate_evidence`, `explain_evidence`, used by `mneme memory explain` and `mneme-desktop` claim inspection) to verify cited source spans via `verify_span_range`.
- Extend `mneme_store::verify_workspace` and `mneme workspace verify` to audit present `.obao4` outboards (failing closed with `corrupt-outboard` on length or Merkle mismatch) and expose deterministic `rebuild_outboard` from the canonical blob.

## Capabilities

### New Capabilities

- `bao-tree-span-proofs`: `bao-tree` BLAKE3 outboard storage, `O(log N)` verified range reads, outboard scrubbing in `mneme workspace verify`, and `iroh-blobs` 16 KiB chunk-group compatibility.

### Modified Capabilities

None. Builds on `default-blake3-digest` and `add-workspace-verify`.

## Impact

- Affected specs: `bao-tree-span-proofs`
- Affected crates: `mneme-store`, `mneme-memory`, `mneme-cli`
- Backward compatibility: Canonical blob bytes, `ContentDigest`, `mneme-kernel`, and legacy SHA-256 blobs are unchanged; outboards are optional/lazy and deterministically rebuildable from canonical blobs.
