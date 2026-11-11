# Tasks: add-notes-vault

## 1. Vault inventory and creation

- [x] 1.1 Add a bounded `mneme-doc` document listing query returning stable identity, revision, title, path, and entity; verify deterministic ordering, scope filtering, and removal of forgotten documents.
- [x] 1.2 Add vault note creation that validates the title, refuses path collisions, writes an exact AsciiDoc working file, and commits through the document coordinator; verify no record exists after refusal and a retry commits once.
- [x] 1.3 Add wiki-link parsing, deterministic title/path resolution, unresolved and ambiguous reporting, and bounded backlink scanning; verify drafts are not link targets and oversized scans are labeled incomplete.

## 2. Reading and writing

- [x] 2.1 Add the AsciiDoc-subset preview parser with headings, paragraphs, lists, code, quote, admonition, rule, and inline spans; verify exact block/span output and that unsupported constructs are skipped without raw markup.
- [x] 2.2 Replace the stacked page with the three-pane shell: notes sidebar, editor plus rendered preview, and a tabbed context panel; verify each pane renders with real content headlessly.
- [x] 2.3 Wire live preview, note switching, preview toggle, and vault shortcuts; verify a save conflict keeps the draft and preview and that opening a note outside scope is denied.

## 3. Context and acceptance

- [x] 3.1 Keep links, properties, table, graph, inspector, checkpoint, and recall reachable from the context panel; verify the memory panels still render and link results clear on revision or generation change.
- [x] 3.2 Register the `ui/notes` acceptance suite and declare the `notes-vault` capability; verify the suite passes in development acceptance and the strict plan records the capability as implemented.
