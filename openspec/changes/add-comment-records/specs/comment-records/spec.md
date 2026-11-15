# Comment records

## ADDED Requirements

### Requirement: Comments are records that never edit notes

A comment SHALL be a record naming its actor, scope, note, revision and text
range or block, with optional reply-to and mentions; writing or resolving a
comment SHALL NOT change the note, and a comment about an older revision SHALL
say so.

#### Scenario: Commenting on a paragraph

- **WHEN** the reader comments on a paragraph
- **THEN** a comment record is committed and the note's text is unchanged

### Requirement: Comments from others are reviewed first

Comments from another device or an agent SHALL arrive in the Inbox with their
provenance and SHALL be shown beside the note only after the reader accepts
them.

#### Scenario: An agent's comment

- **WHEN** an agent comments on a note
- **THEN** the comment waits in the Inbox until the reader accepts it

### Requirement: Scopes decide what is shared

Comments SHALL travel only in the scopes a device exports and SHALL be imported
only from scopes and signers the device accepts, through authenticated import;
Mneme SHALL NOT co-edit notes live between applications.

#### Scenario: An unaccepted scope

- **WHEN** a bundle of comments arrives for a scope the device does not accept
- **THEN** the import refuses it and names the scope
