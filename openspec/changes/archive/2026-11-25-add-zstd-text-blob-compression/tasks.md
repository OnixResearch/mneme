# Tasks: add-zstd-text-blob-compression

## 1. Engine blob compression (`mneme-store`)

- [x] 1.1 Add `BlobCompression` (`None` default, `Zstd` opt-in) to `mneme-store::Workspace` and `payload::is_compressible_media_type` for `text/*`, `application/json`, `application/xml`, `+json`, `+xml`.
- [x] 1.2 Implement `MNZSTD01` framed `zstd` staging, transparent `read` / `verify` / `blob_is_present` / `read_range` decompression, legacy uncompressed fallback, and fail-closed corruption checks.
- [x] 1.3 Add unit and workspace integration tests covering compressed `text/*` round-trip, uncompressed binary/PDF storage, legacy uncompressed reads, identical record digests, and fail-closed corruption handling.

## 2. Application pin sync (`mneme`)

- [x] 2.1 Sync `Cargo.toml`, `Cargo.lock`, `flake.nix`, and `flake.lock` to the updated `mneme-core` revision and pass `just check`.
