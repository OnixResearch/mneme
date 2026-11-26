## 1. Engine (`mneme-core`)

- [x] 1.1 Add `bao-tree = "0.16.1"` (`default-features = false, features = ["fs"]`) to `mneme-store` and implement `outboard` module (`16 KiB` chunk groups, `>= 64 KiB` threshold, `.obao4` sidecars, `ensure_outboard`, `rebuild_outboard`, `verify_span_range`).
- [x] 1.2 Wire outboard staging, retention purge/orphan cleanup, and `verify_workspace` (`IssueKind::CorruptOutboard`, `outboards_checked`) in `mneme-store`.
- [x] 1.3 Wire `mneme-memory` (`validate_evidence` and `explain_evidence`) to verify cited source spans via `verify_span_range`.
- [x] 1.4 Add unit and integration tests covering multi-MiB range reads without full-file reads, 1-byte range/outboard corruption, SHA-256 and small-blob fallback, deterministic rebuild, retention purge, and `iroh-blobs` streaming compatibility.

## 2. App (`mneme`)

- [x] 2.1 Sync `mneme-core` pin across all 5 pin files (`Cargo.toml`, `Cargo.lock`, `crates/mneme-android/Cargo.lock`, `flake.nix`, `flake.lock`), expose `outboardsChecked` in `mneme workspace verify` JSON output, and add CLI integration tests.
- [x] 2.2 Add OpenSpec change and validate all planning, formatting, clippy, test, and Octet gates.
