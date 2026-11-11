# Tasks: add-note-management

## 1. Document and vault operations

- [x] 1.1 Extend the document move request with an optional title and commit title/path changes in one revision; verify identity, source bytes, lineage, and conflict behavior are preserved.
- [x] 1.2 Add vault rename, archive, and restore operations over document moves with destination-collision refusal and draft refusal; verify archived notes keep identity and restore to the original path.
- [x] 1.3 Add bounded committed-source content search with title/path/source matching, bounded snippets, result/scan limits, and explicit skipped/incomplete labels; verify empty, partial, and bounded results are not absence.

## 2. Shell integration

- [x] 2.1 Add note-settings controls for rename, archive/restore, and draft refusal; verify the open note reloads with the new title/path and identity after each commit.
- [x] 2.2 Add the archived toggle and submitted content-search results to the sidebar; verify archived notes are hidden by default and search hits open the matched note.

## 3. Acceptance

- [x] 3.1 Register the `ui/note-management` suite and declare the `note-management` capability; verify the suite passes in strict acceptance and the change archives with its baseline.
