# Design: add-block-references

## Context

The rendered view already splits a note into parts that keep blocks whole, the
note index is built per committed revision, and links resolve by title or file
name with an optional `#Heading`. Notes are plain Markdown or AsciiDoc files
that other tools also edit, so any identity must live in the text and survive
those tools.

## Goals

- Reference, embed and open one block of a note, in both formats.
- Keep references working across edits, renames and imports from Logseq and
  Obsidian.
- Edit Markdown lists as outlines without leaving the rendered view.

## Non-goals

- Turning every note into an outline, or storing blocks outside the files.
- Live transclusion editing (editing an embedded block in place).
- Block-level evidence anchors in the engine; that is a separate engine change.

## Decisions

### 1. Identity lives in the text

A Markdown block's id is a trailing ` ^id` on its last line, as Obsidian
writes it (`[A-Za-z0-9-]{1,64}`). A Logseq `id:: <uuid>` property line
directly under a bullet is read as that bullet's id, so an imported graph keeps
working, but Mneme writes `^id`. An AsciiDoc block's id is its native anchor:
a `[#id]` attribute line before the block or an inline `[[id]]` at its
start; Mneme writes `[#id]`. Ids are unique within a note; a duplicate keeps
its first occurrence and is reported. Alternatives considered: ids in a
sidecar file (lost when another tool edits the note) and ids on every block
(noisy files, rejected by Obsidian users).

### 2. Ids appear only when asked for

**Copy block link** assigns a short random id when the block has none, as one
undoable edit, and copies `[[Note#^id]]`. Nothing else writes ids.

### 3. Resolution through the index

The index records each note's block ids and their source ranges per revision.
`[[Note#^id]]` resolves the note as links do today and then the id;
`![[Note#^id]]` embeds the block (a list item with its children), one level
deep like note embeds. `((uuid))` resolves vault-wide only when exactly one
note holds that id, and is otherwise reported as ambiguous or missing. A link
whose id is gone shows as broken in the Links tab.

### 4. Edits and renames

The marker travels with its text, so edits keep references; renaming a note
rewrites `Note#^id` like `Note#Heading`. Deleting a marker breaks the
references to it, which the Links tab lists.

### 5. Outliner editing of Markdown lists

In the rendered view a list item is a block: Tab and Shift+Tab indent and
outdent it with its children, Alt+Up and Alt+Down move it among its siblings,
a toggle collapses its children, and **Zoom into block** shows only it and its
subtree under a breadcrumb of its ancestors. Each command is one source edit
and one undo step. Collapsed state is a view setting kept per vault, not
written into the note (Logseq's `collapsed:: true` is read but not written).

### 6. History, forgetting and evidence

Ids are note text, so every revision carries them and history comparisons can
follow a block by id. Forgetting a note's content removes its blocks from the
index; references to them show as unavailable and nothing re-creates them.
Evidence keeps citing a revision and byte range; citing `(revision, block id)`
needs an engine anchor change and is left to a later proposal.
