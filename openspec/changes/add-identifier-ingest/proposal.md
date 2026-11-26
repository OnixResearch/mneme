# Identifier-driven bibliographic ingestion (`mneme ingest`)

## Why

[#93](https://github.com/OnixResearch/mneme/issues/93) adds explicit,
operator-invoked bibliographic ingestion (`mneme ingest --arxiv <ID>` and
`--doi <DOI>`) so papers enter the workspace with canonical metadata,
deterministic citation keys (`citekey`), immutable provenance blobs, and
source-first AsciiDoc notes without relying on noisy PDF cover-page title
extraction or implicit network access during preview or recall.

## What Changes

- Add `mneme ingest <root> --arxiv <ID> | --doi <DOI> --scope <class:local>`
  with strict fail-closed identifier validation and canonical normalization.
- Fetch and normalize bibliographic metadata (arXiv Atom API, CrossRef REST API)
  behind a mockable `HttpTransport` trait so all unit and CLI integration tests
  run deterministically offline.
- Generate deterministic citation keys (`<author><year><word>`, e.g.
  `quek2026memo`) and disambiguate collisions within the target scope.
- Commit deterministic `Entity` (`paper`), `SourceRevision` (JSON metadata
  provenance and optional `--retain-pdf` PDF original), and source-first
  AsciiDoc `Document` records idempotently without duplicating entities or
  source blobs.

## Capabilities

### New Capabilities

- `identifier-ingest`: explicit operator-invoked arXiv/DOI metadata resolution,
  deterministic citekeys, optional PDF retention, and idempotent workspace
  ingestion.

### Modified Capabilities

None.

## Dependencies

- `add-canonical-workspace`
- `add-asciidoc-documents`
- `add-evidence-memory`
