# structured-views Specification

## Purpose
Notes that carry properties in their front matter or header, shown side by
side as tables and boards from view blocks in other notes, with board cards
moved by committing a property, and the vault's links drawn as a graph.

## Requirements

### Requirement: Notes carry properties

The shell SHALL read a note's properties from Markdown front matter fields or
AsciiDoc header attributes, with a text, number, date, checkbox or list kind,
and SHALL list them for the open note.

#### Scenario: Fields and kinds are read

- **WHEN** a Markdown note's front matter holds a status, a date, a checkbox and a list
- **THEN** the note's properties are those four, each with its value and kind, in source order

### Requirement: Properties are edited as source

Editing, adding or removing a property SHALL change only that property's lines
of the source, as one undoable edit, adding front matter or a header entry when
needed, and SHALL refuse a name or value that is not one line.

#### Scenario: A property is added and removed

- **WHEN** the reader adds a due date to a note and later removes its status
- **THEN** the front matter gains the date line and loses the status line, and other lines are unchanged

### Requirement: Views show notes as tables and boards

A `mneme-view` block SHALL show the notes it selects from the committed index —
by tag, folder or all, filtered by properties, sorted, limited — as a table of
property columns or a board of lanes grouped by a property, and SHALL say why
when its definition cannot be read.

#### Scenario: A filtered, sorted table

- **WHEN** a view selects a tag's notes whose status is not done, with status and due columns, sorted by due
- **THEN** the table lists those notes by due date, notes without a date last, with their values

#### Scenario: A malformed view is refused

- **WHEN** a view names an unknown setting
- **THEN** it shows the error with the line number and no notes

### Requirement: A board card moves by its property

Moving a card to a neighbouring lane SHALL set the note's group property to
that lane's value and commit it, editing the open note's source in place, and
SHALL refuse a note that has unsaved changes.

#### Scenario: A card moves to done

- **WHEN** the reader moves another note's card from todo to done
- **THEN** that note's committed source says done and the board shows it in the done lane

### Requirement: The link graph is drawn

The shell SHALL draw the notes within two links of the open note, or the most
linked notes of the vault, with their links, laid out the same way for the
same index, and a click on a note SHALL open it.

#### Scenario: The vault graph

- **WHEN** the reader shows the whole vault's graph
- **THEN** it holds the most linked notes first, each link once, at the same positions every time
