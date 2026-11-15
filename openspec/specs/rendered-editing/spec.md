# rendered-editing Specification

## Purpose
A note read and written in one rendered view: a clicked part opens as its
source in place, its edits go through the note's editing path, and the whole
source stays one keystroke away.

## Requirements

### Requirement: A note is read and written in one rendered view

The shell SHALL show the open note rendered at full width as parts, SHALL open
a part's source in place when the reader clicks it, and SHALL keep every other
part rendered.

#### Scenario: Editing a paragraph

- **WHEN** the reader clicks a paragraph and types
- **THEN** only that paragraph's lines of the source change and the note's other parts stay rendered

### Requirement: Parts keep blocks whole

A note SHALL split into parts at blank lines and headings, keeping fenced code,
front matter, comments, AsciiDoc delimited blocks and headers, lists and the
attribute lines of a block whole, and rendering part by part SHALL show the
same blocks as rendering the whole note.

#### Scenario: A code block with a blank line

- **WHEN** the reader opens a fenced code block that contains a blank line
- **THEN** the whole block, both fences included, opens as one part

### Requirement: Editing a part edits the note

An edit in an open part SHALL go through the note's editing path, so undo,
redo, drafts, autosave, find, link completion and checklist toggles behave as
in the source editor.

#### Scenario: Undo across two parts

- **WHEN** the reader edits one part, then another, then undoes twice
- **THEN** the second edit is undone first and then the first

### Requirement: Moving between parts

An arrow key that cannot move inside the open part SHALL open the neighbouring
part, Escape SHALL render every part, and writing below the last part SHALL
start a part of its own.

#### Scenario: Down from the last line

- **WHEN** the caret is on the open part's last line and the reader presses Down
- **THEN** the next part opens with the caret at its start

### Requirement: The whole source stays one step away

Ctrl+E and the Edit source control SHALL switch between the rendered view and
one editor over the whole source, keeping the caret.

#### Scenario: Back to rendered

- **WHEN** the reader switches to the source, moves the caret and switches back
- **THEN** the part holding the caret opens
