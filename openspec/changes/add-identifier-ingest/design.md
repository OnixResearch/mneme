# Design: identifier-driven bibliographic ingestion

## Authority and boundaries

- Network access is strictly opt-in and occurs only when the operator invokes
  `mneme ingest`. Preview and recall paths never perform network calls.
- All HTTP calls go through `ingestcmd::transport::HttpTransport` with bounded
  response sizes (4 MiB metadata, 256 MiB PDF) and explicit HTTP(S) scheme
  checks. Production uses `CurlTransport`; unit tests use `MockTransport`;
  CLI integration tests use a local `TcpListener` with endpoint overrides.
- Identifier parsing (`ingestcmd::identifier`) validates arXiv IDs (new-style
  `YYMM.NNNN[N][vN]` and old-style `archive/YYMMNNN[vN]`) and DOIs (`10.<reg>/<suffix>`),
  refusing empty inputs, whitespace, path traversal, queries, and fragments.

## Workspace records and idempotency

- Canonical external IDs (`arxiv:<id>`, `doi:<doi>`, `citekey:<key>`) are
  recorded in `Entity` properties (`entity-type: paper`).
- Existing entities in the target scope matching `arxiv:<id>` or `doi:<doi>` are
  reused so re-ingesting by arXiv ID or DOI is idempotent and never duplicates
  entities, documents, or source blobs.
- Normalized bibliographic metadata is retained as an immutable `SourceRevision`
  (`application/json`, `Acquisition::Imported`), and `--retain-pdf` retains the
  exact `%PDF-` bytes as a `SourceRevision` (`application/pdf`, `Acquisition::Imported`).
- A source-first AsciiDoc note (`papers/<citekey>.adoc`) is imported via
  `mneme_doc::Documents::import_working_file` with a deterministic `document_id`.
- `--convert epub|both` fails closed until #88 lands.
