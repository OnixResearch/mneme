# vault-sync Specification

## Purpose
A folder vault shared between devices through a file-sync tool: each device keeps
its own workspace, copies the tool keeps when two devices change one note are
compared and settled instead of imported, and unfinished git merges are listed.

## Requirements

### Requirement: Copies a sync tool keeps are conflicts

A folder sync SHALL recognise Syncthing, Dropbox and Nextcloud conflict copies
by name. It SHALL treat Finder's numbered duplicates and OneDrive's uppercase
device suffixes as possible copies when there is a same-folder note with the
base name. When the corresponding note exists, the sync SHALL offer a comparison
with its committed source instead of importing the copy as a new note.

#### Scenario: A Syncthing copy beside a note

- **WHEN** a folder holds `Beds.md` and `Beds.sync-conflict-20260501-101010-ABCDEFG.md`
- **THEN** only `Beds.md` becomes a note and the copy is reported with its removed and added lines

#### Scenario: A possible cloud conflict

- **WHEN** the same folder contains `Beds.md`, `Beds 2.md` and `Beds-LAPTOP.md`
- **THEN** the two suffixed files are listed for review instead of silently becoming notes

### Requirement: A conflict is settled by one choice

Settling a conflict SHALL keep the note and delete the copy, commit the copy's
text as the note's next revision and delete the copy, or rename the copy so it
becomes a note of its own; it SHALL refuse a note with unsaved changes and a
file that is not a copy of the note.

#### Scenario: Using the other version

- **WHEN** the reader uses the other version of `Beds.md`
- **THEN** the note's committed source and its file hold the copy's text and the copy is gone

#### Scenario: A draft is protected

- **WHEN** the note has unsaved changes
- **THEN** using the other version is refused and the copy stays

### Requirement: A conflict decision is bound to its comparison

A decision SHALL name the committed note identity and revision and the exact
copy bytes used in that comparison. If either changes before the action,
Mneme SHALL refuse and refresh the review. Consuming the copy SHALL check the
displaced file, never unlink a later entry at its original path, and preserve
an update made while the note was saving.

#### Scenario: Another editor updates the viewed copy

- **WHEN** the reader has reviewed a copy that is then changed before they choose **Keep this version**
- **THEN** the decision is refused, the updated copy stays, and the comparison refreshes

#### Scenario: The copy changes during a save

- **WHEN** the reader uses the reviewed version and the sync tool updates the copy during publication
- **THEN** the committed note holds the reviewed text, the updated copy is preserved and the Inbox refreshes the comparison

### Requirement: Unfinished merges are listed

The shell SHALL list notes whose committed source holds git conflict markers
outside fenced code.

#### Scenario: A merge left in a note

- **WHEN** a note holds `<<<<<<<`, `=======` and `>>>>>>>` lines
- **THEN** the Inbox lists it until the markers are removed and saved

### Requirement: The workspace stays on its device

Opening or creating a folder vault with an in-folder workspace SHALL ensure
the workspace directory is listed in the folder's git and Syncthing ignore
files, preserving other lines and writing nothing if already listed. The
palette command SHALL let the reader retry. The desktop SHALL warn when this
setup fails or the location appears to require another sync-client exclusion.

#### Scenario: Ignoring the workspace

- **WHEN** the reader opens a folder whose `.gitignore` lists other files
- **THEN** both files list `/.mneme` and a second run changes nothing

### Requirement: A missing working file has two explicit recovery choices

A missing working file SHALL leave its note committed. The Inbox SHALL offer
to restore the exact committed file without overwriting an existing path, or
to forget the reviewed note after confirmation. Both actions SHALL refuse a
stale note or a path that is no longer missing when checked. Forgetting SHALL
refuse a note that has unsaved changes.

#### Scenario: Restoring or forgetting a missing file

- **WHEN** a committed file disappears from a folder
- **THEN** the reader can restore its committed bytes without creating another revision, or explicitly forget the note through retention
