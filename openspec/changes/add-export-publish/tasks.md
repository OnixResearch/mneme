## 1. Pure rendering

- [x] Add scope-bound selection, relative HTML pages, an index page, pinned-image artifacts, and the PDF 1.4 writer in the desktop preview library; unit tests cover internal/outside links, copied images, xref structure, supported text, and WinAnsi substitutions.
- [x] Keep filesystem effects in the desktop shell; exports read a fresh scoped index and write create-new files only into an empty destination directory.

## 2. Desktop commands

- [x] Add **Export note as HTML…**, **Export note as PDF…**, and **Export folder as a site…** palette commands with destination and folder-or-tag input.
- [x] Report the PDF writer's WinAnsi replacements, omitted raster images, and unexpanded dynamic views.

## 3. Acceptance and records

- [x] Register `ui/export` with real folder-vault cases for offline relative links, folder and tag selection, outside-set text, pinned image copies, valid PDF content, and forgotten-note exclusion.
- [x] Add the `export-publish` capability declaration and mapping.
- [x] Run the listed Rust, acceptance, Octet, OpenSpec, and Node checks; record actual results in the branch hand-off.
