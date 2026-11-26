# Tasks: add-identifier-ingest

## 1. Identifier normalization, transport, and metadata parsing

- [x] 1.1 Implement strict arXiv ID and DOI validation and canonical normalization in `crates/mneme-cli/src/ingestcmd/identifier.rs` with unit tests for valid and malformed inputs.
- [x] 1.2 Implement `HttpTransport`, `CurlTransport`, and `MockTransport` in `crates/mneme-cli/src/ingestcmd/transport.rs` with bounded response sizes and HTTP(S)-only enforcement.
- [x] 1.3 Implement arXiv Atom XML and CrossRef JSON metadata parsers and deterministic citekey generation in `crates/mneme-cli/src/ingestcmd/metadata.rs` with offline unit tests.

## 2. CLI command, idempotent workspace commit, and integration tests

- [x] 2.1 Implement `mneme ingest` in `crates/mneme-cli/src/ingestcmd.rs` and wire it in `crates/mneme-cli/src/main.rs`.
- [x] 2.2 Add offline end-to-end CLI integration tests in `crates/mneme-cli/tests/ingest.rs` covering arXiv ingest with `--retain-pdf`, idempotent replay, DOI `--dry-run` and commit, and fail-closed error paths.
