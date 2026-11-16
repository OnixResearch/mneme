# comment-records Specification

## Purpose
Comment records let the reader, other devices and agents discuss a note without editing it: comments, replies and resolutions are records shown in a Comments tab, comments from elsewhere wait in the Inbox, and the record exchange shares only the scopes a device chooses.

## Requirements

### Requirement: Comments are records that never edit notes

A comment SHALL be a record naming its actor, scope, note, the note's text revision and optionally a block or range, with optional reply-to and mentions. Writing, replying or resolving SHALL NOT change the note; a reply and a resolution SHALL be later records, a resolved comment SHALL NOT be resolved again, and a comment about an earlier revision SHALL say so.

#### Scenario: Commenting on a note

- **WHEN** the reader comments on a note
- **THEN** a comment record is committed and the note's text is unchanged

#### Scenario: A reply and a resolution

- **WHEN** the reader replies to a comment and resolves it
- **THEN** the reply shows under the comment, the thread shows as resolved, and resolving it again is refused

#### Scenario: A comment about an earlier text

- **WHEN** the note is edited after a comment was written
- **THEN** the comment is marked as about an earlier version of the note

### Requirement: Comment text is bounded

Comment text SHALL be non-blank and at most 16,384 bytes after trimming; other text SHALL be refused without committing a record.

#### Scenario: A blank comment

- **WHEN** the reader posts a blank or oversized comment
- **THEN** it is refused and no comment is listed

### Requirement: Comments from others are reviewed first

Comments from another device or an agent SHALL arrive proposed, SHALL wait in the Inbox with their author and note until the reader accepts or dismisses them, and SHALL be shown beside the note only once accepted. The agent API SHALL admit only a proposed comment whose actor is the calling agent. An accepted resolution SHALL resolve the comment it names; a dismissed comment SHALL be kept, never shown, and never resolve one.

#### Scenario: An agent's comment

- **WHEN** an agent records a comment on a note
- **THEN** the comment waits in the Inbox until the reader accepts it, and an agent's comment that is not proposed is refused

#### Scenario: A comment from another device

- **WHEN** a comment arrives through the record exchange
- **THEN** it waits in the Inbox, and accepting it shows it beside the receiving device's copy of the note

#### Scenario: A resolution from another device

- **WHEN** a resolution arrives through the record exchange
- **THEN** accepting it resolves its comment and dismissing it leaves the comment open

### Requirement: Scopes decide what is shared

A device SHALL export only the scopes it names, keeping records, barriers and note references in other scopes on the device, and SHALL import from a trusted peer only the scopes accepted from that peer, refusing before import a bundle that carries any other scope and naming it. Mneme SHALL NOT co-edit notes live between applications.

#### Scenario: An unaccepted scope

- **WHEN** a bundle of comments arrives in a scope the device does not accept from its signer
- **THEN** the import refuses it, names the scope, and nothing reaches the Inbox
