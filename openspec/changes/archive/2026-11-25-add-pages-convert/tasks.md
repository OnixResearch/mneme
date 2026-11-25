## 1. Engine helper (`mneme-core`)

- [x] 1.1 Add `Documents::save_derived_source` in `mneme-doc` reusing `Document` + `SourceRevision` + `DocumentAnchor` validation and `build_derived_source` provenance.
- [x] 1.2 Add unit/integration test for `save_derived_source` provenance and idempotent replay.

## 2. CLI & Conversion Pipeline (`mneme`)

- [x] 2.1 Implement `mneme pages convert` and optional `--convert` on `mneme pages import` in `mneme-cli`.
- [x] 2.2 Implement bounded `pdftotext`/`pdfinfo`, opt-in `arxiv-html` (with `<math>` TeX preservation), and fail-closed OCR diagnostics.
- [x] 2.3 Implement deterministic IR -> AsciiDoc and IR -> EPUB 3 emitters.
- [x] 2.4 Add CLI/integration tests covering fixture PDF -> AsciiDoc + EPUB 3, `derived` provenance verification, original PDF bit-for-bit preservation, `mneme-recall` indexing/retrieval, scanned-PDF failure diagnostic, and idempotent replay.
