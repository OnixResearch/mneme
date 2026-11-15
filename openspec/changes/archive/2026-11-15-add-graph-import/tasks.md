## Tasks

- [x] 1.1 Add deterministic Logseq and Notion conversion in `mneme-notes`, including bounded RFC 4180 CSV parsing; verified by `cargo test -p mneme-notes` and the import-converter unit cases.
- [x] 1.2 Add bounded desktop folder discovery, vault commits, report-note creation and palette folder forms; verified by desktop shell tests and `ui/import` acceptance cases.
- [x] 1.3 Add synthetic Logseq and Notion trees with manifest, capability and suite registration; verified by `logseq-pages-journal-links-properties-and-report` and `notion-pages-database-csv-view-and-report`.
- [x] 1.4 Specify supported formats, limits, retained constructs and report behavior; verified by `node scripts/openspec.mjs validate add-graph-import --strict`.
