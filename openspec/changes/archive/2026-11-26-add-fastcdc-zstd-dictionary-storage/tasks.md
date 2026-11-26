# Tasks: add-fastcdc-zstd-dictionary-storage

## 1. Content-addressed Zstd dictionaries (`mneme-store`)

- [x] 1.1 Add `train_zstd_dictionary`, `stage_dictionary`, `read_dictionary`, `dictionary_path`, `BlobCompression::ZstdDictionary`, and `Workspace::stage_zstd_dictionary`.
- [x] 1.2 Implement `MNZSTD02` 48-byte dictionary-pinned framing, `application/preserves` media-type eligibility, legacy raw/`MNZSTD01` compatibility, and fail-closed missing/corrupt dictionary checks.

## 2. FastCDC chunked blob storage (`mneme-store`)

- [x] 2.1 Implement deterministic Gear-hash normalized FastCDC chunker (`FastCdcConfig`, `BlobChunking::FastCdc`, `fastcdc_chunk_spans`) and `MNCDC01\0` manifest encoding/validation in `crates/mneme-store/src/chunking.rs`.
- [x] 2.2 Wire `BlobChunking` onto `Workspace` and `stage_with_policy`, implement chunk deduplication under `blobs/chunks/`, `read` / `verify` / `read_range` / `blob_is_present`, and keep `cleanup_orphans` scoped to hash-algorithm directories.
- [x] 2.3 Add unit and workspace integration tests covering dictionary size reduction, 1-line edit FastCDC chunk deduplication, `ContentDigest` parity, `recover()` compatibility, and fail-closed corruption/missing checks.

## 3. Application pin sync and OpenSpec (`mneme`)

- [x] 3.1 Sync `Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, and `flake.lock` to the updated `mneme-core` revision, register `add-fastcdc-zstd-dictionary-storage` in `docs/experiments.json`, and pass `just check` and `verify-core-dependency.mjs checks`.
