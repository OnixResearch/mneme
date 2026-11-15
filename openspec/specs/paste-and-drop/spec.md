# paste-and-drop Specification

## Purpose
Images and note files taken in the way other note apps take them: pasted
from the clipboard or dropped on the window, attached after the part that
holds the caret, and note files opened or imported.

## Requirements

### Requirement: Dropped images are attached

Dropping PNG or JPEG files on the window SHALL attach them to the open note in
the order dropped through the bounded image import, SHALL attach files dropped
while a command runs once it finishes, and SHALL refuse other files with a
reason.

#### Scenario: Two images dropped together

- **WHEN** the reader drops two images while a command runs
- **THEN** both are attached, in order, once it finishes

### Requirement: Attached images follow the caret's part

Attached images SHALL be added as one undoable edit, in a part of their own
after the part that holds the caret, or at the end of a note being read, and
every other byte of the note SHALL be kept.

#### Scenario: Images after a paragraph

- **WHEN** images are attached while a paragraph is open
- **THEN** they follow that paragraph, and one undo removes them all

### Requirement: Pasting takes images and copied files

Pasting in an editor SHALL attach a clipboard image or copied image files, and
SHALL paste the clipboard's text when it holds neither.

#### Scenario: A screenshot on the clipboard

- **WHEN** the reader pastes while the clipboard holds an image
- **THEN** the image is attached to the note with the caption "Pasted image"

### Requirement: Dropped note files are opened or imported

A dropped Markdown or AsciiDoc file SHALL open the note when the folder vault
holds it, and SHALL otherwise become a new note named after the file holding
its text; a file that is not UTF-8 text SHALL be refused.

#### Scenario: A note from elsewhere

- **WHEN** the reader drops a Markdown file from outside the vault
- **THEN** a new note named after the file opens with the file's text
