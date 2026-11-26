# Design: Fix Storage Erasure, Framing/Outboard Interop, & Legacy SHA-256 Dispatch

## Unified Content-Object Layer

1. **Framing-Aware `outboard` (`crates/mneme-store/src/outboard.rs`):**
   - Inspect the magic prefix of `blob_path(root, digest)` before attempting raw `.obao4` verification:
     - **Raw BLAKE3 (`>= 64 KiB`):** $O(\log N)$ `.obao4` range verification (existing fast path).
     - **FastCDC (`MNCDC01\0`):** parse manifest, identify only chunks overlapping `[start, end)`, verify each covering chunk's digest against its manifest entry, and slice `[start, end)`. Skip `.obao4` creation on `ensure`/`stage_file`.
     - **Zstd (`MNZSTD01` / `MNZSTD02`):** decompress via `payload::read` (verifying full digest & length) and return the requested range. Skip `.obao4` creation.
   - `stage_file` dedup hits check framing before invoking `outboard::ensure`.
2. **Deterministic FastCDC Chunk & Zstd Dict Erasure / GC (`dedup.rs`, `sweep.rs`, `recovery.rs`, `payload.rs`):**
   - Namespace chunk & dictionary paths by hash algorithm (`blobs/chunks/<algo>/<ab>/<hex>` and `blobs/dicts/<algo>/<ab>/<hex>`, reading legacy un-namespaced paths on read/GC for backward compatibility).
   - During `purge_retention_blob` / `purge_restored_blob` (under the exclusive sweep lock): if the removed blob is a `MNCDC01\0` manifest or `MNZSTD02` dict-framed blob, collect its referenced chunk/dict digests; after removing the manifest, sweep any chunk/dict digest no longer referenced by any surviving live manifest in `blobs/<algo>/`.
   - Teach `BlobFiles::next`, `cleanup_orphans`, and `verify::find_orphans` to inventory `blobs/chunks/` and `blobs/dicts/` and flag/clean unreferenced chunks and dicts.
3. **Complete Algorithm Dispatch for Legacy SHA-256 Workspaces:**
   - Replace hardcoded default-BLAKE3 calls with `*_with(digest.algorithm())` across `sweep.rs` (`purge_working_copy`, `participant_file_decision`, `include_source_record_digest`), `recovery.rs` (`read_record_envelope`), `portability/file.rs` (`ArchiveWriter::write_blob`, `ArchiveReader::blob`), `portability/ingest.rs` & `rebuild.rs` (`SourceBlobDraft::inline_with_algorithm`), and `publishing.rs` (`rebuild_staged_blob`, plus re-streaming `file.path` when `bytes` is empty).
4. **Workspace Directory Hygiene & `verify` Completeness:**
   - Update `is_workspace_directory` (`coordinator/mod.rs:4088-4098`) to allow `transfers` and `sync`.
   - Extend `verify_workspace`: `Quick` mode verifies existence/size of referenced FastCDC chunks & Zstd dicts; `Full` mode verifies chunk/dict digests, flags stray/corrupt `.obao4` files on framed blobs, reports orphan chunks/dicts, and checks SQLite `#89` metadata projection parity against active head records.
   - Route `stage_file`, `stage_import_candidate_blobs`, `stage_publication_blobs`, and `restore_staged_blobs` through `StoragePolicy`.

## Verification Plan

- Retention/erasure test: commit a FastCDC-chunked secret blob, execute `forget`/purge, assert zero chunk files containing secret bytes remain under `blobs/chunks/` and `verify_workspace(Full)` passes.
- Cross-feature interop test: commit Zstd, Zstd-dict, and FastCDC blobs, verify `View::explain`, `verify_span_range`, `stage_file` dedup hit, and `verify_workspace(Quick & Full)` all succeed and detect 1-byte chunk/dict corruption.
- Legacy SHA-256 end-to-end test: open a SHA-256 fixture workspace and exercise retention purge, suppression ledger export/apply, portable archive export/restore, and `verify_workspace(Full)`.
- Retention verification test on a workspace containing `transfers/` and `sync/` directories.
