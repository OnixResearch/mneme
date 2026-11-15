# Design: add-rendered-editing

## Context

The note pane held `state.editor`, the whole source and the source of truth
for undo, drafts, autosave and find, beside a preview parsed from the draft on
every change. iced's text editor can color and restyle spans but cannot hide
markup or change text size, so markers cannot be hidden inside one editor.

## Goals

- Read and write in one place, at full width, without hiding the source.
- Keep one source of truth: every edit goes through the existing typing path.

## Non-goals

- Hiding markup inside an editor, or WYSIWYG editing of rendered text.
- Selecting across parts; dragging parts to reorder them.

## Decisions

### 1. Parts

`outline::parts` splits a note into line ranges: runs of non-blank lines,
with headings alone, fenced code, front matter, HTML comments, AsciiDoc
delimited blocks and the AsciiDoc header whole across blank lines, lists whole
across blank lines between items, and AsciiDoc attribute, anchor and title
lines kept with their block. Blank lines between parts belong to none.

### 2. Rendering part by part

`preview::parse_parts` parses each part on its own and keeps every part's
blocks in one list with each part's range of it, so embeds, views and images
resolve as before. A part after the first is read after a blank line, so its
first line is never taken for front matter or a document title; checklist
lines are shifted to count from the note's first line. The acceptance suite
checks that rendering part by part equals rendering the whole note.

### 3. One source, a second editor

The open part is a second editor holding that part's lines. Its caret and
selection are carried into the source editor; an edit is performed in the
source editor at the same place through the typing path, and the part editor
is rebuilt from the source editor's lines after every change. The open part is
always the part holding the source caret, or that caret's line alone when it
is blank between parts, so undo, find and completion move it with the caret.
Opening another part ends the open undo step.

### 4. Moving and leaving

An arrow or page motion that cannot move inside the part opens the previous
part at its end or the next at its start. Escape renders every part. A click
that no part takes opens the note's last line; when that line is empty under a
part, the first edit there adds a blank line so the text becomes a part of its
own. A note's leading title part is shown as the pane's heading.

### 5. Source view

Ctrl+E and **Edit source** switch to one editor over the whole note and back;
switching back opens the part holding the caret. Notes over the preview bound
show the source only.
