# note-navigation Specification

## Purpose
Moving between notes and keeping their links whole: a quick switcher and a
command palette, back and forward, tabs, a folder view and tags, an outline
with heading links, Markdown embeds, renames that relink every other note in
the same revision, and deletion that forgets a note after a confirmation.

## Requirements

### Requirement: Notes open from a quick switcher

The shell SHALL open a quick switcher that ranks notes by how well their title,
then their path, matches the typed query, with archived notes after every
other match, and SHALL open the chosen note.

#### Scenario: A fuzzy query opens a note

- **WHEN** the user opens the switcher, types letters of a title in order and presses Enter
- **THEN** the best match opens, a title match above a path match and an archived note last

### Requirement: Commands run from a palette

The shell SHALL offer a command palette that ranks its available commands by
the typed query and runs the chosen one.

#### Scenario: A command runs by name

- **WHEN** the user opens the palette, types part of a command's name and presses Enter
- **THEN** that command runs and the palette closes

### Requirement: Back, forward and tabs follow the notes opened

The shell SHALL keep a bounded history of the notes opened, step back and
forward through it without recording a visit, drop the forward part when
another note opens, and keep up to eight opened notes as tabs; closing the
active tab SHALL show its neighbour.

#### Scenario: Stepping back and closing a tab

- **WHEN** the user opens three notes, goes back twice, forward once, opens a fourth note and closes its tab
- **THEN** the third note shows, no forward step remains, and the first three notes remain as tabs

### Requirement: Folders and tags organize the list

The sidebar SHALL list notes as folders, each before its notes and with its
note count, collapsible; it SHALL count tags from Markdown front matter,
Markdown prose outside code and the AsciiDoc tags attribute, and SHALL list
only a chosen tag's notes.

#### Scenario: A tag narrows the list

- **WHEN** notes carry tags in front matter, prose and an AsciiDoc attribute and the user chooses one tag
- **THEN** the counts include every source of tags and only the notes with that tag are listed

### Requirement: Headings outline a note and links name them

The shell SHALL list the open note's headings, outside code and front matter,
and move the caret to a chosen heading; a link naming a note and a heading
SHALL open that note at the heading.

#### Scenario: A heading link moves the caret

- **WHEN** the user follows a link to another note's heading
- **THEN** that note opens with the caret on that heading's line

### Requirement: Embeds show a note in place

A Markdown line that is exactly an embed SHALL show the named note, or the
section under its named heading, in the preview from the committed text, one
level deep, and SHALL show a link with the reason when the note or heading is
missing.

#### Scenario: A section is embedded

- **WHEN** a note embeds another note's heading
- **THEN** the preview shows that heading and the blocks up to the next heading of its level or higher

### Requirement: A rename relinks in one revision

Renaming, archiving or restoring a note SHALL rewrite every other note's wiki
links that resolve to it to name its new title, keeping headings and aliases,
and SHALL commit those rewrites and the move in one revision or not at all.

#### Scenario: Inbound links follow a rename

- **WHEN** two notes link to a note by title, path and heading, and it is renamed
- **THEN** both links name the new title, code spans are unchanged, and the workspace has one new revision

### Requirement: Deletion forgets a note after confirmation

Deleting a note SHALL ask for confirmation and then forget the note's source,
so its content, working file and derived records leave the vault and the same
bytes cannot be imported again.

#### Scenario: A deleted note leaves no trace

- **WHEN** the user confirms deleting a note
- **THEN** it is no longer listed or openable, its file is gone, and another note is shown
