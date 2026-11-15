# note-templates Specification

## Purpose

Provide reusable Markdown and AsciiDoc starting notes in `templates/`, fill supported title and date/time variables when used, and keep template insertion undoable without copying valid Markdown front matter into an existing note.

## Requirements

### Requirement: Templates stay out of ordinary note projections

Notes below `templates/` SHALL be omitted from ordinary note lists, structured views, search, graph and inbox projections while remaining openable from the switcher and folder tree.

#### Scenario: A vault contains a reusable template
- **WHEN** ordinary notes and a note under `templates/` are indexed
- **THEN** ordinary projections show only ordinary notes and the switcher and folder tree can still open the template

### Requirement: New notes fill a selected template

Creating a note from a template SHALL fill `{{title}}`, `{{date}}`, `{{time}}` and `{{date:FORMAT}}`, preserve the filled source including front matter, and leave unknown variables unchanged while reporting them.

#### Scenario: A template contains supported and unknown variables
- **WHEN** a new note is created from that template
- **THEN** supported variables are filled, front matter is retained, and unknown variables remain in braces and are reported

### Requirement: Template insertion is one undoable body edit

Inserting a template SHALL omit valid Markdown front matter, place its filled body after the caret's rendered part or at the source caret, and replace the note source through one undoable edit.

#### Scenario: A reader inserts a template with front matter
- **WHEN** the reader inserts it in rendered or source mode
- **THEN** only the filled body is added and one undo restores the exact previous source
