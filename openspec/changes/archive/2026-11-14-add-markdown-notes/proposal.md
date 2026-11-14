# Add Markdown notes

## Why

Obsidian, Logseq and most notes users keep their notes in Markdown. Mneme only
read AsciiDoc: a `.md` file imported as AsciiDoc lost its title, showed `#`
headings and `- [ ]` tasks as plain text, treated `----` rules as listing
blocks that hide links, and could not be created from the desktop. Markdown
has to be a first-class note format before a folder of Markdown notes can be
opened in place or imported from Obsidian.

## What Changes

- The note format follows the path: `.md` and `.markdown` (in any letter case)
  are Markdown, every other path is AsciiDoc, in the engine and in the app.
- The engine reads Markdown sources: the title comes from front matter `title:`
  or the first `# ` heading outside fenced code; the entity binding is the
  front matter `entity-id:`; there are no includes or anchors, so `include::`
  lines are text and `[[...]]` is a wiki link; extraction reads Markdown
  paragraphs; the source is stored as `text/markdown`; the engine preview
  renders a restricted, escaped Markdown subset; and binding a note patches
  only its front matter `entity-id` line.
- Wiki links in Markdown notes skip fenced code, keep commas in targets, and
  are not hidden by `----` rules.
- The source editor highlights Markdown: front matter, headings, lists,
  checklist boxes, quotes, fences, rules, comments, links, images, tags,
  strong, emphasis and code.
- The reading view renders Markdown: headings, paragraphs with hard breaks,
  nested lists with checklist boxes, fenced code, quotes, Obsidian callouts,
  pipe tables, rules and image lines, hiding front matter and comments.
- New notes are created in a chosen format; the default is the vault's
  majority format. A rename cannot change a note's format, and an attached
  image is inserted in the note's own syntax.

## Capabilities

### New Capabilities

- `markdown-notes`: Markdown as a note format in the engine and the desktop.

### Modified Capabilities

- `notes-vault`: notes are created as AsciiDoc or Markdown working files.
- `note-editing`: highlighting follows the open note's format.

## Impact

Engine (`OnixResearch/mneme-core` `ea7e6726d55ad569d67b52948226f0222f1701f1`):
new `mneme_doc::markdown` module, format routing in header parsing, includes,
anchors, extraction, binding and preview, processor version `mneme-doc/0.3`.
App: `mneme_notes::Format`, format-aware wiki links and highlighting, the
vault's preferred format, the desktop Markdown reading view, format choice on
creation, format-preserving rename and image insertion, and the `ui/markdown`
acceptance suite. AsciiDoc behavior is unchanged.

## Dependencies

- [add-editor-essentials](../2026-11-14-add-editor-essentials/proposal.md)
  supplies the highlighter, checklist toggles and editor shell.
- [add-vault-index](../2026-11-14-add-vault-index/proposal.md) supplies the
  index that parses links and picks the default format.
- [add-asciidoc-documents](../2026-11-10-add-asciidoc-documents/proposal.md)
  supplies the document engine the Markdown format extends.
