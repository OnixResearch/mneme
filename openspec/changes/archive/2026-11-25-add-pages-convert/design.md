# Design: `mneme pages convert`

## Architecture

1. **Source admission (read-only)**:
   Resolve `--source` (`SOURCE/REVISION`, `SOURCE@REVISION`, or `mneme-pages:SOURCE/REVISION`), verify scope ownership, `application/pdf` media type, `Pages` extent, and bounded byte length, and read the exact retained PDF bytes without mutating the original.

2. **Backend cascade**:
   - `arxiv-html`: requires `--allow-network`. Extracts arXiv ID from `--source-url` or PDF metadata/text, fetches `https://arxiv.org/html/<id>` with bounded size/timeout, and parses HTML5 sections while preserving `<math alttext="...">` / `<annotation encoding="application/x-tex">` as AsciiDoc `stem:[...]` / `latexmath:[...]` and EPUB XHTML math text.
   - `pdftotext` (default offline): runs `pdfinfo` (preferring `/Title` metadata over line-1 heuristics) and `pdftotext` under `prlimit` / bounded output & wall-clock limits. Normalizes hyphenation and multi-column/blank-line structure into sections and paragraphs. Fails closed if `pdftotext` is unavailable or produces empty text (scanned PDF diagnostic).
   - `ocria-nano` / `unlimited-ocr`: fails closed with a clear diagnostic when the OCR runtime is not configured.
   - `auto`: tries `arxiv-html` when `--allow-network` is enabled and an arXiv ID is known, then falls back to `pdftotext`.

3. **Structured IR & Deterministic Emitters**:
   - Both AsciiDoc and EPUB 3 are emitted from the same `ConvertedDocument` IR (`title`, `authors`, `abstract_text`, `sections`).
   - AsciiDoc includes header attributes (`:source_pdf_digest:`, `:source_revision:`, `:conversion_backend:`, `:conversion_backend_version:`, optional `:source_url:`), section headings, and math blocks.
   - EPUB 3 is built in pure Rust using `flate2` (stored `mimetype` first, deflated `META-INF/container.xml`, `OEBPS/content.opf`, `OEBPS/nav.xhtml`, `OEBPS/style.css`, and chapter XHTML5 files with fixed DOS timestamps for bit-for-bit determinism).

4. **Provenance & Idempotency**:
   - Derived `.adoc` is committed via `mneme_doc::Documents::save_derived_source` with `DerivedAcquisition::new(upstream_pin, backend, backend_version)` and deterministic `idempotency_key` + `document_id`.
   - Optional retained `.epub` is committed via `mneme_memory::build_derived_source` with `application/epub+zip`.
