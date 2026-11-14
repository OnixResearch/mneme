# draft-custody Specification

## Purpose
How desktop editing sessions keep independent, versioned, recoverable drafts with explicit recovery, exact cleanup and generation-fenced writes.

## Requirements

### Requirement: Editing sessions own isolated draft versions

The desktop SHALL persist every recoverable unsaved source in a document- and
session-bound version. A session SHALL have an exclusive durable ownership
lease while its controller is active. A save or discard SHALL affect only the
exact version and content identity owned by that controller; it MUST NOT
overwrite or delete another session's draft or a newer version.

#### Scenario: Independent windows preserve both drafts

- **WHEN** two controllers edit the same document and persist different text
- **THEN** each session remains independently discoverable
- **AND** discarding or successfully saving one session leaves the other
  session's unsaved text recoverable

#### Scenario: A late background save finishes after newer text

- **WHEN** an older saved command completes after the same editor has persisted
  a newer draft version
- **THEN** completion removes at most the exact older version
- **AND** the newer version remains available for recovery

### Requirement: Recovery preserves live and abandoned sessions

Draft inventory MUST be bounded, complete and non-mutating, never unlinking writer temporaries. A restart MAY adopt one unambiguous abandoned session; live ownership MUST remain intact. Multiple independent candidates MUST be exposed for explicit selection, never silently chosen. Legacy bytes MUST migrate unchanged; malformed finals MUST be quarantined without changing committed source.

#### Scenario: Multiple drafts require explicit recovery

- **WHEN** inventory finds more than one independent draft session
- **THEN** opening does not silently select or delete either draft
- **AND** a user-selected candidate can be recovered without displacing a live
  owner

#### Scenario: A flushed temporary is inspected while its writer is active

- **WHEN** a reader inventories a session while its temporary file remains open
  by the writer
- **THEN** the reader never removes the temporary
- **AND** the bounded inventory either reports the complete candidate or an
  incomplete diagnostic while preserving its bytes

### Requirement: Forget inventories and purges every owned draft artifact

The retention participant SHALL inventory and purge all final, temporary,
quarantine, and session-ownership artifacts for every forgotten document. It
SHALL inspect the complete bounded participant tree after planned purges,
preserve unrelated documents, and report unknown, inaccessible, failed, or
escaping artifacts as incomplete/unavailable. It MUST NOT use unrestricted
recursive deletion as an ownership substitute.

#### Scenario: Forget removes a production quarantine and interrupted write

- **WHEN** a production controller quarantines malformed bytes or a writer
  stops after flushing a session temporary, and the document is forgotten
- **THEN** every known target-document draft artifact is removed or recorded
  unsettled
- **AND** `physical_cleanup_complete` agrees with an independent filesystem
  inspection

#### Scenario: Unknown or escaped participant data remains honest

- **WHEN** the participant contains an unknown, inaccessible, or symlinked
  descendant
- **THEN** the cleanup receipt is incomplete/unavailable
- **AND** the engine does not follow the path or delete unrelated bytes

### Requirement: Draft writes respect current eligibility and canonical CAS

Every draft write SHALL acquire the workspace shared eligibility guard and
verify the pinned generation before writing. Every generation-advancing
operation SHALL acquire the exclusive workspace file lock before the SQLite
writer lock. A stale controller MUST NOT recreate draft bytes after a forget
barrier. Saving recovered text SHALL retain existing document revision
compare-and-swap, idempotency, and publication conflict handling.

#### Scenario: A forget barrier races a stale editor

- **WHEN** a draft write holds the shared eligibility guard before a barrier
- **THEN** the barrier waits and subsequently inventories the write
- **WHEN** the barrier advances first
- **THEN** a writer pinned to the older generation is refused before creating
  any artifact

#### Scenario: A stale base conflicts with a newer committed source

- **WHEN** a recovered draft is based on a source revision superseded by an
  external edit
- **THEN** canonical compare-and-swap refuses an unsafe overwrite
- **AND** the recoverable draft remains available for resolution
