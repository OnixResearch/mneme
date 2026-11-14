## ADDED Requirements

### Requirement: Independent versioned desktop drafts

Drafts MUST use independent session IDs and increasing versions. Bounded discovery MUST return every recoverable candidate read-only, never unlinking writer temporaries. Recovery among multiple candidates MUST be explicit. Candidates MUST survive until their own successful commit/discard or a durable same-session successor. Save/discard MUST compare exact identity to preserve newer text. Legacy bytes MUST migrate unchanged. Canonical CAS and publication-conflict rules MUST remain enforced.

#### Scenario: Independent editors preserve unsaved text

- **GIVEN** two controllers edit the same document from one base revision
- **WHEN** both persist distinct unsaved text and either controller discards
  its own draft
- **THEN** the discarded session's artifact is removed and the other session's
  text remains independently discoverable byte-for-byte

#### Scenario: Recovering one of several candidates

- **GIVEN** a document has multiple recoverable session/version candidates
- **WHEN** the user selects one candidate to recover
- **THEN** only that candidate is adopted and every other candidate remains
  available without being overwritten

#### Scenario: A stale save completes after newer text

- **GIVEN** a save begins for draft version V and the editor persists version
  V+1 before that save completes
- **WHEN** the older save completion runs
- **THEN** it removes at most V and V+1 remains recoverable

#### Scenario: Legacy draft migration preserves exact bytes

- **GIVEN** the legacy document-only draft file contains valid supported source
  bytes
- **WHEN** session discovery migrates it
- **THEN** the session artifact contains exactly the same bytes before the
  candidate is shown to the user
