# Tasks

- [x] 1.1 Add `ContentDigest::of_source_reader`, `SourceBlobDraft::from_file`, and `payload::stage_file` in `mneme-core` (`OnixResearch/mneme-core#11`).
- [x] 1.2 Add `mneme document import-batch` subcommand with glob expansion and atomic single-revision commit.
- [x] 1.3 Extend `BlobDocument` in `mneme.workspace-command` v1 to accept mutually exclusive `bytes` or `filePath`.
- [x] 1.4 Add tests for 500-file batch import + replay, 21 MiB `filePath` blob digest equivalence, changed-file refusal, and mutual-exclusion refusal.
