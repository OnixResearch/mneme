# phone-reading Specification

## Purpose
Phone reading shows a note on the Android companion the way the desktop renders it, opens linked notes there with Back through the notes the links left, and scrolls by dragging.

## Requirements

### Requirement: The phone renders notes

The phone's note page SHALL render the note's blocks with the desktop's
renderer (headings, paragraphs with links, lists, tables, highlighted code,
quotes, admonitions and footnotes), SHALL name the images and view blocks it
does not draw, and SHALL show the source on request.

#### Scenario: Opening a note with a table and code

- **WHEN** the reader opens a synced note with a heading, a table and a code block on the phone
- **THEN** the page shows a heading, a table and highlighted code rather than the Markdown source

### Requirement: Links open notes on the phone

A tapped wiki link, block link or `((uuid))` SHALL open the note it names
through the note index, and Back SHALL return through the notes the links
left before it leaves the note page.

#### Scenario: Following a link and going back

- **WHEN** the reader taps `[[Seeds]]` in a note and then presses Back twice
- **THEN** Seeds opens, Back returns to the first note, and the second Back returns to the list

### Requirement: Dragging scrolls on Android

On Android a drag SHALL scroll the content under the finger and SHALL NOT
click what it started on, and a tap SHALL still click.

#### Scenario: Scrolling the note list

- **WHEN** the reader drags up across the list of notes
- **THEN** the list scrolls and no note opens
