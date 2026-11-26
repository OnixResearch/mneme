# Design: Transparent zstd compression for text/* source-bytes blobs

## On-disk framing

- Compressed blobs on disk use a 16-byte header: `MNZSTD01` (8-byte magic) followed by the 8-byte little-endian `u64` uncompressed byte length, followed by the `zstd` compressed stream (level 3).
- `payload::read` first checks `sha256(disk_bytes) == *digest.as_bytes()`. Any legacy uncompressed blob (even one whose raw bytes happen to begin with `MNZSTD01`) matches immediately and is returned without decompression.
- If the raw hash does not match and the file begins with `MNZSTD01`, `payload::read` bounds the expected uncompressed length (`<= 256 MiB`), streams decompression with `.take(expected_len + 1)`, verifies `decompressed.len() == expected_len`, and verifies `sha256(&decompressed) == *digest.as_bytes()`, failing closed with `Failure::CorruptBlob` on any mismatch.
- `payload::blob_is_present` checks `metadata.len() == expected_length` first (zero-read fast path for uncompressed blobs), and otherwise inspects only the 16-byte `MNZSTD01` header for `expected_length`.
- `payload::read_range` peeks the first 8 bytes; if `MNZSTD01` is present, it delegates to `payload::read` and slices the verified uncompressed range.

## Media-type eligibility

- `payload::is_compressible_media_type` strips optional `;...` parameters and returns `true` for `text/*`, `application/json`, `application/xml`, `*+json`, and `*+xml` (case-insensitive).
- Binary and already-compressed formats (`application/pdf`, `application/epub+zip`, `image/png`, `image/jpeg`, `application/octet-stream`, etc.) are stored uncompressed.
