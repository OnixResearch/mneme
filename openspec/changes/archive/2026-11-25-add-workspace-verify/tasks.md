# Tasks

- [x] 1.1 Implement `mneme_store::verify_workspace` (`VerifyMode::{Full, Quick}`, `VerifyReport`, `VerifyIssue`, `OrphanBlob`) in `mneme-core/crates/mneme-store/src/coordinator/verify.rs`
- [x] 1.2 Add `mneme-store` integration tests in `mneme-core/crates/mneme-store/tests/verify.rs` (healthy, single-byte corruption, deleted blob, truncated blob, orphan reporting, tampered manifest digest, dangling source blob)
- [x] 2.1 Wire `mneme workspace verify <ROOT> [--quick]` in `crates/mneme-cli/src/main.rs` and `crates/mneme-cli/src/workspacecmd.rs`
- [x] 2.2 Add CLI integration test in `crates/mneme-cli/tests/verify.rs`
- [x] 3.1 Run `just planning`, `just fmt`, `just rust-lint`, and `mneme-cli` verify tests
