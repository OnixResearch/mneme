# portable-backup Specification

## Purpose
Back up committed records, retained source bytes and retention decisions for a
chosen vault scope and restore them into a new workspace without copying a live
database or replacing an existing vault.

## Requirements

### Requirement: One committed scope in a portable archive
The CLI SHALL back up one explicitly selected scope from a pinned committed workspace. The archive SHALL carry eligible revision history, exact retained notes and attachment bytes, scoped memory records and applicable retention decisions without copying the live database, drafts or working files.

#### Scenario: Export retained material
- **WHEN** a scope contains records, notes with prior revisions and attached sources
- **THEN** the archive carries their eligible history and exact retained bytes
- **AND** omissions are reported by reason without exporting foreign-scope records

### Requirement: Verify before a fresh restore becomes visible
Restore SHALL validate the bounded archive and its bytes, rebuild and verify the admitted histories through the engine, and publish a new workspace without replacing any existing destination. Damage or refusal SHALL NOT publish a partial workspace.

#### Scenario: Restore independently of the old workspace
- **WHEN** a verified archive is restored into a new destination without the source workspace
- **THEN** its eligible current records, typed history and exact retained sources are readable
- **AND** unambiguous current working files use the committed bytes

#### Scenario: Refuse damage or an occupied destination
- **WHEN** the checksum fails or the destination is occupied
- **THEN** no existing workspace is replaced and no partial restore is published

### Requirement: Retention survives the move
Export SHALL omit forgotten material and declare applicable suppression and pruning decisions. Restore SHALL install them before replay, preserving replay refusal for the affected identities or content and reporting omissions or relinked predecessors.

#### Scenario: Restore after forgetting
- **WHEN** a scoped backup was made after an applicable forget
- **THEN** the forgotten records and bytes are absent after restore
- **AND** later attempts to replay suppressed content remain refused
