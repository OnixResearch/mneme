# Tasks

## Phase 1 — Framing-Aware Outboards & FastCDC/Zstd Erasure GC
- [x] Make `outboard::{verify_span_range, ensure, rebuild}` (`mneme-core/crates/mneme-store/src/outboard.rs`) framing-aware for `MNZSTD01`, `MNZSTD02`, and `MNCDC01\0` blobs, and guard `stage_file` (`payload.rs:1173`) against creating `.obao4` sidecars for framed blobs.
- [x] Namespace FastCDC chunks & Zstd dicts by algorithm (`blobs/chunks/<algo>/`, `blobs/dicts/<algo>/`) with backward-compatible read fallback (`dedup.rs:319-337`).
- [x] Implement mark-and-sweep GC for `blobs/chunks/` and `blobs/dicts/` in `sweep.rs`, `recovery.rs`, `payload.rs` (`BlobFiles::next`, `cleanup_orphans`), guaranteeing forgotten FastCDC payloads are physically erased from disk.

## Phase 2 — Legacy SHA-256 Algorithm Dispatch Fixes
- [x] Fix `sweep.rs:1249, 1653, 2194` (`include_source_record_digest`, `participant_file_decision`, `purge_working_copy`) to hash using `*_with(algorithm)`.
- [x] Fix `recovery.rs:380` (`read_record_envelope`) and `publishing.rs:723-745` (`rebuild_staged_blob`, incl. re-streaming `file.path`) for SHA-256 and streamed blobs.
- [x] Fix `portability/file.rs:142, 251`, `portability/ingest.rs:608`, and `rebuild.rs:162` so portable archive export/restore/ingest preserve SHA-256 `ContentDigest`s without `CorruptBlob` mismatches.

## Phase 3 — `verify`, Retention Whitelist, & Staging Policy Consistency
- [x] Whitelist `transfers` and `sync` in `is_workspace_directory` (`coordinator/mod.rs:4088-4098`).
- [x] Extend `verify_workspace` (`verify.rs:393-486, 938-946`) to audit FastCDC chunks & Zstd dicts in `Quick`/`Full` modes, flag stray/corrupt `.obao4` files on framed blobs, include `chunks/`/`dicts/` in orphan detection, and verify SQLite `#89` metadata projection parity.
- [x] Route `stage_file`, `stage_import_candidate_blobs`, `stage_publication_blobs`, and `restore_staged_blobs` through `StoragePolicy`.
- [x] Add end-to-end tests for FastCDC erasure, Zstd/FastCDC `verify_span_range` + `View::explain`, legacy SHA-256 retention/portability, and `transfers/`/`sync/` retention; verify all core & app gates pass.
