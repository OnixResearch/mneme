# folder-vaults Specification

## Purpose
A folder of Markdown or AsciiDoc files opened in place as a vault: the
workspace lives in the folder's hidden `.mneme` directory, notes stay plain
files where they are, edits made by other editors are imported on sync, and
links may name a note by its file name as Obsidian links do.

## Requirements

### Requirement: A folder opens in place

The shell SHALL open an existing folder of note files as a vault without moving
or copying a file, keeping the workspace in the folder's hidden `.mneme`
directory, and notes it creates, saves, renames or archives SHALL be files in
that folder. Only `.md`, `.markdown` and `.adoc` files outside hidden
directories SHALL be notes.

#### Scenario: Files become notes where they are

- **WHEN** a folder holds Markdown and AsciiDoc files, a hidden settings directory and other files, and is opened
- **THEN** each note file is a note titled by its front matter, first heading or file name, and every file keeps its bytes

### Requirement: Hidden paths are never working files

In a folder vault the engine SHALL refuse a working path through a hidden
directory or to a hidden file, and its working-tree cleanup SHALL NOT enter
hidden directories.

#### Scenario: The workspace cannot be written as a note

- **WHEN** a publication or read names a path under `.mneme` or another hidden directory
- **THEN** it is refused as a path escape and nothing is written

### Requirement: Edits made elsewhere are imported

A sync SHALL compare the folder's note files with the committed notes, import
each added file as a new note and each changed file as a new revision of its
note, report committed notes whose file is gone without removing them, and run
when the vault opens and periodically while no command runs.

#### Scenario: An external edit and a new file arrive

- **WHEN** another editor changes one note file, adds another and deletes a third
- **THEN** the next sync commits the changed bytes and the new note, and reports the deleted file's note as missing

### Requirement: Mneme's own writes are not read back

A sync SHALL NOT import a file whose newest publication is pending or failed,
and SHALL resume pending publications before it walks the folder.

#### Scenario: A save is not imported again

- **WHEN** the user saves a note and the folder is synced
- **THEN** the file holds the saved bytes and the sync imports nothing

### Requirement: Refused files are reported until they change

A file the engine refuses to import SHALL be reported with its reason and
SHALL NOT be imported again until its bytes change.

#### Scenario: A fixed file is imported

- **WHEN** a file with an invalid binding is synced twice and then fixed
- **THEN** the first sync reports it, the second does not retry it, and the sync after the fix imports it

### Requirement: Links may name a note by its file name

A link target that matches no note title, path or path stem SHALL resolve by a
note's file name without its extension, and SHALL be ambiguous when two notes
share that file name.

#### Scenario: An Obsidian link resolves by file name

- **WHEN** a note links `[[Seed List]]` and the only note at `Reference/Seed List.md` is titled differently
- **THEN** the link resolves to that note
