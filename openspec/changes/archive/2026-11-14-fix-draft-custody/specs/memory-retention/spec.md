## ADDED Requirements

### Requirement: Bounded desktop draft participant inventory

Bounded inventory MUST plan and verify all targeted final, temporary, quarantine and owner-lock artifacts, preserving unrelated documents. Unknown, inaccessible, malformed, unsupported or escaping/symlink entries MUST make inventory/cleanup incomplete and MUST NOT be followed or deleted. Receipts MUST use independent post-purge audits. Writes and generation advances MUST lock workspace before SQLite; stale-generation writes MUST fail before recreating any artifact.

#### Scenario: A crash temporary and quarantine are forgotten

- **GIVEN** a targeted draft session contains a flushed final, interrupted
  temporary, quarantined malformed candidate, and owner-lock metadata
- **WHEN** a forget operation completes physical participant purge
- **THEN** every targeted artifact is absent, the receipt reports complete
  cleanup, and an unrelated document's session artifacts remain unchanged

#### Scenario: Unknown or escaping session entry blocks completeness

- **GIVEN** a targeted draft tree contains an unrecognized entry or a symlink
  to a path outside the registered participant root
- **WHEN** inventory and cleanup are evaluated
- **THEN** the result is incomplete and no escaped or unrecognized bytes are
  followed or deleted

#### Scenario: A stale editor cannot resurrect a forgotten draft

- **GIVEN** a draft writer captured generation G and a forget barrier advances
  the workspace generation before the writer acquires the shared write lock
- **WHEN** the writer attempts to persist its candidate
- **THEN** the write is refused before creating a final or temporary artifact
