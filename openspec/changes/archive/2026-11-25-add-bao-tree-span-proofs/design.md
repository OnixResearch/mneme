## Context

Mneme defaults new blobs to `HashAlgorithm::Blake3`, where `ContentDigest` stores the raw 32-byte BLAKE3 root hash over exact bytes under `blobs/blake3/<ab>/<hex>`. `bao-tree` computes deterministic Merkle trees whose root equals that exact BLAKE3 digest.

## Decisions

1. **Sidecar format and threshold**: Large BLAKE3 blobs (`>= 64 KiB`) store pre-order `bao-tree` outboards (`BlockSize::from_chunk_log(4)`, 16 KiB chunk groups, raw 64-byte hash pairs without length prefix) at `blobs/blake3/<ab>/<hex>.obao4`. This matches `iroh-blobs` verified streaming while leaving canonical blob files and `ContentDigest` untouched.
2. **Read-only `verify_span_range`**: Seeks and verifies only the covering 16 KiB chunk group(s) and `O(log N)` ancestor hash pairs when `.obao4` is present, failing closed (`CorruptBlob`) on any hash or size mismatch rather than falling back. Small BLAKE3 blobs (`< 64 KiB`), un-outboarded BLAKE3 blobs, and legacy SHA-256 blobs fall back cleanly to streaming full-blob verification.
3. **Outboard scrubbing and lifecycle**: `verify_workspace` reports `outboardsChecked` and fails closed with `corrupt-outboard` when a present `.obao4` has the wrong length (quick + full) or fails deterministic recomputation from the canonical blob (full). `rebuild_outboard` regenerates `.obao4` deterministically from the verified canonical blob. Retention purge and orphan cleanup remove companion `.obao4` files alongside purged/swept blobs.
4. **Evidence span inspection**: `mneme-memory` (`validate_evidence` and `explain_evidence`) verifies cited `SourceSpan` excerpts via `verify_span_range` instead of loading entire source files.
5. **Kernel invariance**: `mneme-kernel` remains untouched; excerpt windowing continues to use `mneme_kernel::extent::excerpt_window` and `floor_boundary`.
