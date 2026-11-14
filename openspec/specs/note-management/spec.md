# note-management Specification

## Purpose
Reversible note rename, archive/restore, and bounded committed-source search
inside one authorized scope.

## Requirements

### Requirement: Rename preserves document identity and source

A note SHALL be renameable by title, logical path, or both in one committed
document revision. The document identity, predecessor lineage, source pin,
includes, binding, anchors, and exact source bytes SHALL remain unchanged. An
empty title or a destination path already used by another note SHALL be
refused before a commit.

#### Scenario: Rename changes title and path

- **WHEN** a committed note is renamed to a new title and path
- **THEN** one document revision carries the new title and path
- **AND** the document identity and source bytes are unchanged

#### Scenario: Rename collision is refused

- **WHEN** the destination path is already used by another document
- **THEN** the rename fails without committing
- **AND** the prior document revision remains authoritative

#### Scenario: Unsaved draft blocks rename

- **WHEN** the open note has a recoverable draft and the user requests a rename
- **THEN** the rename is refused with a reason
- **AND** the draft is retained

### Requirement: Reversible archive and restore

Archiving SHALL move a note under an `archive/` path and restoring SHALL move it
back, both as ordinary document moves that keep identity and source. Archived
notes SHALL be hidden by default and explicitly counted and toggled in the
vault. No archive or restore operation SHALL delete or overwrite a note.

#### Scenario: Archived note is hidden but recoverable

- **WHEN** a note is archived
- **THEN** it does not appear in the default note list
- **AND** it appears under the archived toggle with its identity intact

#### Scenario: Restore returns the note to its path

- **WHEN** an archived note is restored
- **THEN** its path no longer carries the archive prefix
- **AND** its document identity and source are unchanged

#### Scenario: Archive collision is refused

- **WHEN** the archive destination path is already in use
- **THEN** archiving fails with a conflict
- **AND** the existing note is not overwritten

### Requirement: Bounded committed-source search

The vault SHALL provide case-insensitive search over note titles, paths, and
committed source text of every note in the vault index, with explicit result and
source bounds. Results SHALL carry the note identity, path, match kind, match
count, and a bounded snippet, and SHALL state when the result set or the index is
bounded or when sources were skipped. Search SHALL NOT run on every keystroke.

#### Scenario: Content match returns a snippet

- **WHEN** a submitted query appears only in a note's committed source
- **THEN** the result names that note and shows a bounded snippet containing the match

#### Scenario: Bounded search is not absence

- **WHEN** the result limit or the index bound is reached
- **THEN** the result states that it is non-exhaustive
- **AND** no factual absence is claimed

#### Scenario: Search skips unavailable sources explicitly

- **WHEN** a note's retained source is unavailable or exceeds the byte bound
- **THEN** the result reports the skipped note
- **AND** it does not treat the note as having no match
