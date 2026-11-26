# identifier-ingest Specification

## Purpose

Ingest bibliographic papers by arXiv ID or DOI via `mneme ingest`, resolving normalized metadata, deterministic citekeys, optional retained PDFs, and idempotent source-first AsciiDoc documents.

## Requirements

### Requirement: Strict identifier validation and normalization

`mneme ingest` SHALL accept `--arxiv <ID>` or `--doi <DOI>` (mutually
exclusive, one required), validate syntax strictly, normalize to canonical
`arxiv:<id>` or `doi:<doi>` form, and fail closed on malformed identifiers.

#### Scenario: Malformed identifier is refused

- **WHEN** the operator passes a malformed arXiv ID or DOI
- **THEN** `mneme ingest` exits non-zero without network calls or workspace mutation

### Requirement: Offline-testable metadata resolution and deterministic citekeys

`mneme ingest` SHALL resolve title, authors, publication date, abstract, and a
deterministic citation key (`citekey`) from arXiv Atom or CrossRef JSON
responses, failing closed on HTTP errors or missing required metadata.

#### Scenario: arXiv and DOI ingest produce deterministic citekeys

- **WHEN** `mneme ingest` resolves a paper with author `Alice Quek`, year `2026`, and title `Memo: Deterministic Memory & Recall`
- **THEN** the normalized citekey is `quek2026memo`

### Requirement: Idempotent workspace records with immutable provenance

`mneme ingest` SHALL commit deterministic `Entity` (`paper`), `SourceRevision`
(metadata JSON and optional `--retain-pdf` PDF bytes), and source-first
AsciiDoc `Document` records, and re-ingesting the same identifier SHALL NOT
duplicate entities, documents, or source blobs.

#### Scenario: Re-ingesting the same arXiv ID replays idempotently

- **WHEN** `mneme ingest --arxiv 2611.18859 --retain-pdf` is run twice against the same workspace and scope
- **THEN** the second run reports `replayed: true` and `committed: false` with identical `entity_id`, `document_id`, and `pdf_source_id`
