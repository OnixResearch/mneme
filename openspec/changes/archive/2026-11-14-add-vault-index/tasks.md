# Tasks: add-vault-index

## 1. Engine reads and imports

- [x] 1.1 Serve `list_documents`, `list_sources`, scoped `list_sources_in`, `document`, `document_by_path`, `source_bytes` and `anchors` from one `DocumentReads` session that pins one snapshot; verify a scoped listing never returns another scope's documents.
- [x] 1.2 Load retained history only for sources pinned at a non-current revision through `Workspace::record_histories_of`; verify the answers equal a full-history view for current, historical include, pruned and multiply saved sources.
- [x] 1.3 Carry the committed source digest from preparation to the publication check so a save loads its base revision once; verify the existing save, conflict and replay tests.
- [x] 1.4 Add `import_working_files` committing up to 10,000 working files as one revision; verify one revision, receipts, replay, refusal of an invalid member and of empty, repeated and non-canonical paths.
- [x] 1.5 Pass the engine gates (format, Clippy, tests, doctests, strict Octet, full-catalog Octet baseline), publish the engine revision, and advance the Cargo and Nix pins to it.

## 2. Pure notes core

- [x] 2.1 Add `crates/mneme-notes` with wiki-link parsing and resolution, the per-revision note index, exhaustive backlinks, search, the list filter, list windows and the `CatalogSource` port; verify ordering, resolution, backlinks, skipped sources, bounds and window coverage with unit tests.
- [x] 2.2 Declare `crates/mneme-notes/src` as an Octet core scope in both profiles and keep strict Octet clean and the full-catalog baseline limited to accepted families.

## 3. Desktop shell

- [x] 3.1 Read the catalog through one scoped engine session and build the index through the port; keep `Vault::notes`, `links_for`, `search_notes` and `resolve_draft_link` as index-backed reads; verify the vault integration tests.
- [x] 3.2 Hold one index in the shell, derive links, search and link resolution from it, refresh it after commits and revision changes, and drop it on an erasure-generation change; verify a superseded index read is never installed.
- [x] 3.3 Render only the visible rows of an uncapped sidebar list; verify a 1,000-note vault lists and scrolls to its last note in the running window.
- [x] 3.4 Open a note from one engine session, take its property selection from the loaded state, and read the engine panels only while the Engine tab is shown; verify panels load on showing the tab and are reread after a hidden commit.
- [x] 3.5 Open notes through a vault whose startup recovery succeeded with publication resumption only, keeping full startup recovery for vaults and standalone controllers that have not recovered; verify a 10,000-note switch drops from about 1.3 s to about 0.5 s.

## 4. Acceptance and records

- [x] 4.1 Register the `ui/vault-index` suite and declare the `vault-index` capability; verify strict acceptance passes.
- [x] 4.2 Record the measured results, update the documents and archive the change with its baseline.
