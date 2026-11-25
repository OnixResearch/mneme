## 1. Engine (`mneme-core`)

- [x] 1.1 Add `blake3 = "1.8"` to `mneme-core` and `mneme-store`, add `HashAlgorithm::Blake3` as default, and add `StreamingHasher` plus `*_with` helpers.
- [x] 1.2 Update `mneme-store` (`payload`, `catalog`, `commit`, `history`, `publishing`, `recovery`, `sweep`, `verify`, `coordinator/mod.rs`) and `mneme-memory` (`exchange/transfers`) to dispatch on recorded `HashAlgorithm` and support `revisions.manifest_algorithm` migration.
- [x] 1.3 Add tests for new BLAKE3 writes, legacy SHA-256 workspace open/read/verify/append, and mixed SHA-256 + BLAKE3 corruption detection.

## 2. App (`mneme`)

- [x] 2.1 Pin `mneme-core` to the `swarm/102-blake3-digest` commit and update `mneme-cli` / `mneme-eval` raw digest parsing and tests.
- [x] 2.2 Run formatting, clippy, tests, and OpenSpec planning validation.
