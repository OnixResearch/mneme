# note-editing Specification

## Purpose
Editing one note's AsciiDoc source the way notes users expect: undo and redo,
find and replace, source highlighting, `[[` link completion from the vault
index, autosave after a pause, and checklist toggles from the preview, with
every change persisted as the note's draft and every commit made by the
ordinary save command.

## Requirements

### Requirement: Undo and redo

The editor SHALL undo and redo changes to the open note's source in steps of
one word, one run of deletes, one line break, one paste or one change the shell
makes, SHALL persist each restored source as the draft, and SHALL keep at most
500 steps and 16 MiB of history, dropping the oldest steps first.

#### Scenario: Undo steps back one word at a time

- **WHEN** the user types two words and undoes twice
- **THEN** the source loses the second word, then the first
- **AND** returning to the committed source leaves no draft

#### Scenario: A new edit discards redo

- **WHEN** the user undoes a step and then types
- **THEN** the undone step can no longer be redone

### Requirement: Find and replace

The editor SHALL find a one-line query of 1 to 1,000 characters in the source,
with or without letter case, report the matches in source order without
overlap, select a match on request, and replace the selected match or every
match. A search SHALL report at most 10,000 matches and say when it stopped,
and replacing every match SHALL be one undo step that keeps line endings.

#### Scenario: Matches are counted by case

- **WHEN** a source contains a query in three letter-case variants
- **THEN** a search ignoring case finds three matches and a case-matching search finds one

#### Scenario: Replace all is undoable

- **WHEN** the user replaces every match and then undoes
- **THEN** the source returns to its text before the replacement

### Requirement: Source highlighting

The editor SHALL highlight the open note in its own format. For an AsciiDoc
note it SHALL highlight titles, headings, attribute and block attribute lines,
block titles, list markers, checklist boxes, block delimiters, verbatim and
comment block content, admonition labels, links, block macros, strong, emphasis
and monospace text, and SHALL treat text inside listing, literal, passthrough
and comment blocks as block content until the same delimiter closes the block.

#### Scenario: Markup inside a listing block is verbatim

- **WHEN** a listing block contains text that would otherwise be strong
- **THEN** that line is highlighted as verbatim, not strong

### Requirement: Markdown source highlighting

For a Markdown note the editor SHALL highlight front matter, headings, list and
quote markers, checklist boxes, fences and fenced text, rules, comments, links,
images, tags, strong, emphasis and code, and SHALL treat fenced text as
verbatim until a fence of the same character at least as long closes it.

#### Scenario: Markup inside a Markdown fence is verbatim

- **WHEN** a Markdown note's fenced code contains text that would otherwise be emphasis
- **THEN** that line is highlighted as verbatim, and the closing fence ends the block

### Requirement: Link completion

While the caret follows an unclosed `[[` on its line, the editor SHALL offer at
most eight indexed notes whose normalized title or path contains the typed
prefix, title prefixes first, and SHALL replace the prefix with the chosen title
and `]]` as one undo step.

#### Scenario: Completion inserts the chosen title

- **WHEN** the user types `[[Be` in a vault with a note titled Beta and accepts the first candidate
- **THEN** the source contains `[[Beta]]`

#### Scenario: A caret move closes completion

- **WHEN** completion is open and the caret moves elsewhere
- **THEN** no candidates are offered

### Requirement: Autosave

The editor SHALL commit the open note's draft through the save command once two
seconds pass without an edit, and SHALL instead hold the draft, stating why,
while the note is unavailable, the draft is based on an older revision, an
automatic save of the same text failed, or another command is running.

#### Scenario: Typing postpones autosave

- **WHEN** the user edits again before two seconds pass
- **THEN** the draft is not committed until two seconds after the last edit

#### Scenario: A stale draft is held

- **WHEN** the note was committed elsewhere after the draft began
- **THEN** autosave does not commit the draft and states that it needs review

### Requirement: Checklist toggles

The editor SHALL toggle a checklist item from the preview by rewriting only the
box character of its source line, as an undoable draft edit.

#### Scenario: Toggling changes one byte

- **WHEN** the user checks an open checklist item and the note is saved
- **THEN** the committed source differs from the previous one only in that box
