# Add export and publish

## Why

Mneme has no way to share committed notes as portable documents or a static
site. Issue [#36](https://github.com/OnixResearch/mneme/issues/36) asks for
HTML, PDF, folder and tag publication, with scope and forgetting barriers.

## What Changes

- Render one offline HTML page per selected note, with links between included
  notes rewritten as relative page links, embedded CSS, and retained pinned
  PNG/JPEG images copied alongside the pages.
- Write note PDFs with a bounded PDF 1.4 writer using standard Type 1 fonts,
  wrapped text, headings, lists and code; report WinAnsi substitutions and
  omitted image or dynamic-view blocks.
- Build static sites from a folder or tag, with an index page.
- Add destination forms for the HTML note, PDF note and folder/tag site palette
  commands.
- Export only committed notes from the vault's authorized scope. A forgotten
  note or image is not read or copied.

## Capabilities

### New Capabilities

- `export-publish`: offline HTML, bounded PDF, and static-site exports.

### Modified Capabilities

- None.

## Impact

The desktop preview library reuses its bounded AsciiDoc/Markdown blocks for
pure HTML and PDF rendering. The desktop shell reads a fresh scoped vault index,
loads images under that scope, and writes files only to an empty destination
directory. The evaluation harness covers the production vault and renderers.

## Dependencies

- [add-image-attachments](../archive/2026-11-13-add-image-attachments/proposal.md)
  supplies pinned image sources and scoped retained-image reads.
- [add-folder-vaults](../archive/2026-11-14-add-folder-vaults/proposal.md)
  supplies folder and path-based notes.
- [add-markdown-notes](../archive/2026-11-14-add-markdown-notes/proposal.md)
  supplies Markdown note parsing.
