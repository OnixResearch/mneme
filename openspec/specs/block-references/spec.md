# block-references Specification

## Purpose
Block references let a note name one paragraph, heading or list item in its own text, link to it, embed it and find it through the per-revision note index, and let Markdown lists be edited as outlines in the rendered view.

## Requirements

### Requirement: Blocks are named in the note's own text

A block's id SHALL be read from a trailing `^id` marker or a Logseq
`id::` line in Markdown and from a `[#id]` or `[[id]]` anchor in AsciiDoc,
SHALL be unique within its note with duplicates reported, and SHALL be written
only when the reader copies a link to a block that has none.

#### Scenario: Copying a block link

- **WHEN** the reader copies a link to a paragraph without an id
- **THEN** a `^id` marker is added as one undoable edit and `[[Note#^id]]` is copied

### Requirement: Block links and embeds resolve through the index

`[[Note#^id]]` SHALL open the note at the block, `![[Note#^id]]` SHALL show
the block with its children, `((uuid))` SHALL resolve only when one note
holds the id, and a link to a missing block SHALL say so.

#### Scenario: Embedding a list item

- **WHEN** a note embeds a list item by its id
- **THEN** the item and its children are shown from the committed text

### Requirement: Markdown lists edit as outlines

In the rendered view a list item SHALL indent, outdent and move with its
children, collapse its children and be zoomed into, each as one undoable
source edit, with collapsed state kept outside the note.

#### Scenario: Indenting an item

- **WHEN** the reader presses Tab on a list item with children
- **THEN** the item and its children move one level deeper in one undoable edit
