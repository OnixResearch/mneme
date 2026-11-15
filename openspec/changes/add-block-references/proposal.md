# Add block references and outliner editing

## Why

Logseq is an outliner where every bullet is a block that can be referenced,
embedded and zoomed into; Notion pages are blocks; Obsidian links blocks with
`^id`. Mneme's notes are whole documents, so a reader cannot point at one
paragraph or list item, embed it elsewhere, or edit a list as an outline
([#46](https://github.com/OnixResearch/mneme/issues/46)). This proposal decides
how blocks are identified and referenced before any of it is built; it is
registered as an optional proposal in [experiments.json](../../../docs/experiments.json)
and changes nothing until it is implemented.

## What Changes

- A block is a paragraph, heading, list item with its children, quote, table,
  code block or admonition, as the rendered view already splits a note.
- Markdown blocks are named by Obsidian's trailing `^id` marker; Logseq's
  `id:: <uuid>` line is read as the same marker so imported graphs keep their
  references; AsciiDoc blocks use native `[#id]` anchors.
- `[[Note#^id]]` links and `![[Note#^id]]` embeds resolve to a block, and
  Logseq's `((uuid))` resolves when the id is unique in the vault.
- Ids are written only when the reader copies a block link, never silently.
- Outliner editing of Markdown lists in the rendered view: indent, outdent,
  move with children, collapse and zoom into a block.

## Capabilities

### New Capabilities

- `block-references`: block identity, block links and embeds, and outliner
  editing.

### Modified Capabilities

None until implemented.

## Impact

When implemented: the notes core's parts and index (block ids per revision),
link resolution and rename rewriting, the rendered view's embeds, the editor's
outliner commands, and the per-vault settings for collapsed blocks. The engine
is unchanged; evidence anchors at block level are a later engine change.

## Dependencies

- [add-rendered-editing](../archive/2026-11-14-add-rendered-editing/proposal.md)
  supplies the parts a block is.
- [add-vault-index](../archive/2026-11-14-add-vault-index/proposal.md) supplies
  the per-revision index that resolves references.
