# pages-convert Specification

## Purpose

Convert retained PDF page originals into searchable AsciiDoc companion documents and deterministic EPUB 3 exports while preserving the original PDF bytes and recording `derived(source, backend, backend-version)` acquisition provenance.

## ADDED Requirements

### Requirement: Convert retained PDF to derived AsciiDoc and EPUB 3

`mneme pages convert` SHALL read a retained `application/pdf` `source-revision` without modifying or deleting it, extract structured text via the selected bounded backend, commit a derived `.adoc` `document` + `source-revision` (`text/asciidoc`, `acquisition: derived(source, backend, backend-version)`, `derived-from: source`) when `format` includes `adoc`, and emit a deterministic EPUB 3 archive when `format` includes `epub`.

#### Scenario: Offline conversion of a born-digital PDF

- **GIVEN** a retained born-digital PDF `source-revision` `S1`
- **WHEN** `mneme pages convert <ROOT> --scope <SCOPE> --source S1 --format both --out <DIR>` runs offline
- **THEN** a `.adoc` `document` + `source-revision` is committed with `acquisition: derived(S1, pdftotext, <version>)` and `derived-from: S1`
- **AND** a deterministic EPUB 3 file is written to `<DIR>`
- **AND** `mneme pages original` for `S1` returns the exact original PDF bytes unchanged
- **AND** `mneme-recall` retrieves passages from the derived `.adoc` with byte-span citations.

#### Scenario: Empty or scanned PDF fails closed

- **GIVEN** a retained PDF with no embedded text layer
- **WHEN** `mneme pages convert` runs with `--backend pdftotext` or `--backend auto` offline
- **THEN** the command fails closed with a diagnostic naming the empty text layer and OCR fallback, committing no partial document.

#### Scenario: Idempotent replay

- **GIVEN** a PDF `S1` already converted with `--backend pdftotext`
- **WHEN** `mneme pages convert` is re-run with the same `--source`, `--backend`, and `--format`
- **THEN** the command replays the existing derived document and produces identical output without duplicating records.
