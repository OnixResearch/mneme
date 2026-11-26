# Design: FastCDC chunking and content-addressed Zstd dictionaries

## Content-addressed Zstd dictionaries (`MNZSTD02`)

- Trained Zstd dictionaries (`payload::train_zstd_dictionary`) are staged as immutable content-addressed blobs under `blobs/dicts/<first-two-hex>/<hex>` (`payload::stage_dictionary` / `Workspace::stage_zstd_dictionary`), verified against their SHA-256 digest on every read (`payload::read_dictionary`).
- Dictionary-compressed payloads use a 48-byte header: `MNZSTD02` (8-byte magic), 8-byte little-endian `u64` uncompressed length, and 32-byte dictionary SHA-256 digest, followed by the dictionary-compressed Zstd frame (level 3).
- `payload::read` checks `sha256(disk_bytes) == *digest.as_bytes()` first so legacy uncompressed blobs (even those starting with `MNZSTD02` or `MNCDC01\0`) remain readable without migration. `MNZSTD01` blobs decode as before. Any missing or tampered dictionary fails closed with `Failure::MissingBlob` or `Failure::CorruptBlob`.

## FastCDC chunked blob storage (`MNCDC01`)

- `chunking::fastcdc_chunk_spans` implements normalized Gear-hash FastCDC (Xia et al., USENIX ATC 2016) with a deterministic 256-entry 64-bit SplitMix64 Gear table, 64-byte window warm-up ending at `min_chunk_bytes`, and NC-2 normalized bitmasks (`k+2` strong bits before `normal_chunk_bytes`, `k-2` weak bits after). Default parameters: `min = 16 KiB`, `normal = 32 KiB`, `max = 64 KiB`, `min_blob_bytes = 128 KiB`.
- Each chunk is content-addressed by its uncompressed SHA-256 under `blobs/chunks/<first-two-hex>/<hex>` (optionally compressed on disk via `BlobCompression`) and deduplicated across blobs and revisions.
- The top-level blob at `blobs/sha256/<shard>/<hex>` stores an `MNCDC01\0` manifest: 24-byte header (`MNCDC01\0`, `u64` uncompressed length, `u32` chunk count, `u32` reserved flags `= 0`) followed by `chunk_count` 40-byte entries (`[u8; 32]` chunk SHA-256 + `u64` LE chunk length).
- `payload::read` and `payload::verify` verify manifest bounds/totals, read and verify every chunk against its SHA-256 and length, reassemble the exact uncompressed bytes, and verify total length and full-blob SHA-256 `ContentDigest`. `payload::read_range` reads and verifies only the chunks overlapping the requested byte range.
- `BlobFiles` skips non-algorithm subdirectories (`dicts`, `chunks`) during `cleanup_orphans`, keeping dictionaries and shared chunks intact across `Workspace::recover()`.
