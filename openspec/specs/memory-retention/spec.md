# memory-retention Specification

## Purpose
Allow a person or agent to withdraw evidence, limit retained content, and forget information with consistent query eligibility, accountable cleanup, and protection against resurrection.

## Requirements

### Requirement: Distinct scoped retention operations

The system SHALL distinguish valid-time expiry, assertion retraction, source-content pruning, and forget/erasure. Each request MUST resolve to an authorized, versioned impact plan with explicit identity or content selectors, dependent effects, retained metadata, and managed locations before mutation.

#### Scenario: Source pruning preserves only policy-permitted memory

- **GIVEN** a policy permits retaining an accepted assertion and provenance envelope after pruning its original source bytes
- **WHEN** source-content pruning executes under that policy
- **THEN** the assertion may remain eligible, source inspection reports content-pruned, and the operation does not claim the assertion is false or forgotten.

#### Scenario: A selector exceeds the caller's scope

- **GIVEN** a caller has authority over one project and a selector would affect another project's records
- **WHEN** the caller submits the retention request
- **THEN** the request fails without mutating either project or exposing the unauthorized records in its impact report.

### Requirement: Atomic current eligibility barrier

The system SHALL atomically commit suppression entries, applicable lifecycle changes, and a current eligibility generation before reporting logical withdrawal. Every query and write path MUST enforce the current barrier even when using a historical data revision. Unavailable authoritative eligibility state MUST NOT permit affected content to be used.

#### Scenario: A historical snapshot predates forgetting

- **GIVEN** a source was eligible in revision R and a later committed forget barrier suppresses it
- **WHEN** a caller reads revision R after the barrier
- **THEN** the caller cannot retrieve the suppressed payload or use it as support, and the result reports its affected coverage instead of claiming a complete historical reconstruction.

### Requirement: In-flight and cached output revalidation

The system SHALL check current eligibility before publishing query output, cached content, derived records, or pending file writes. If a changed generation invalidates an input, the operation MUST revalidate all affected inputs or stop with an explicit outcome; beginning before the barrier MUST NOT authorize publication after it.

#### Scenario: Forget occurs while a recall result is being assembled

- **GIVEN** recall has loaded a source and a forget barrier commits before the result is published
- **WHEN** recall attempts to return its result
- **THEN** the withdrawn source and dependent snippets are excluded through revalidation or the query is explicitly cancelled or failed; the original cached result is not returned.

#### Scenario: A pending file publication contains forgotten content

- **GIVEN** a committed publication intent still references a source later suppressed by a forget operation
- **WHEN** recovery resumes that pending publication
- **THEN** recovery does not recreate the source in the working files and records the blocked publication outcome.

### Requirement: Dependency-aware support withdrawal

The system SHALL invalidate every proof alternative containing a withdrawn required premise and suppress forbidden dependent semantic copies. A conclusion MAY remain eligible only when the operation permits it and a separate grounded eligible proof survives. Copied summaries or circular ancestry MUST NOT count as independent support; retraction MUST NOT assert the opposite.

#### Scenario: One independent proof survives

- **GIVEN** a conclusion has two proofs rooted in independent sources and a source-specific retraction withdraws one source
- **WHEN** support eligibility is recomputed
- **THEN** the affected proof is invalid and the eligible independent proof can sustain the conclusion; explanations do not present the withdrawn source as eligible support, while retained withdrawn evidence may be inspected with its status when policy permits.

#### Scenario: A summary repeats the only forgotten evidence

- **GIVEN** a summary and a task checkpoint repeat a claim supported only by a selected source
- **WHEN** a forget operation suppresses that source and its dependent semantic copies
- **THEN** neither the summary nor checkpoint can sustain or reveal that claim, and a replacement can use only eligible evidence.

### Requirement: Accountable managed physical cleanup

The system SHALL inventory payload-bearing managed stores and record verified cleanup outcomes for each selected location. A tombstone or deleted index row MUST NOT count as physical cleanup. Logical withdrawal, managed payload removal, retained shared bytes, and unavailable external copies MUST be distinguishable, without claiming forensic media erasure.

#### Scenario: A managed cache fails to purge

- **GIVEN** logical withdrawal succeeded but a registered payload cache returns a cleanup error
- **WHEN** the retention job reports its outcome
- **THEN** the barrier remains effective and cleanup is reported incomplete with the cache's safe error status rather than complete physical deletion.

#### Scenario: A backup is unavailable to the application

- **GIVEN** the retention inventory identifies a backup copy that the application cannot access
- **WHEN** all accessible managed locations finish cleanup
- **THEN** the result identifies the unavailable-copy limitation separately and does not claim that every copy has been erased.

### Requirement: Shared payload and scope safety

The system SHALL account for permitted untargeted references before deleting shared payload bytes. If the selected scope does not authorize removing all such references, the system MUST preserve them and report retained shared bytes without exposing unauthorized owners. It MUST NOT silently broaden a source-specific request into content-wide erasure.

#### Scenario: Two scoped sources share a content-addressed blob

- **GIVEN** a targeted source shares a blob with an untargeted permitted source outside the caller's authority
- **WHEN** source-specific forgetting executes
- **THEN** the targeted source becomes ineligible, the other source is unaffected, and the result reports that physical bytes remain without identifying the inaccessible source.

### Requirement: Durable replay and restore suppression

The system SHALL retain policy-defined minimal suppression metadata without forgotten text and enforce it during import, replay, rebuild, and derived writes. Application-supported restore MUST apply current suppression state before exposing restored data and MUST fail publication if required suppression state is unavailable.

#### Scenario: An old snapshot is rebuilt after forgetting

- **GIVEN** a historical snapshot contains a source whose identity is in the current suppression ledger
- **WHEN** an index rebuild or replay reads that snapshot
- **THEN** the source and its forbidden derivatives are not republished, even if they were eligible at the historical revision.

#### Scenario: Restore cannot obtain the required current suppression ledger

- **GIVEN** a backup contains pre-forget data and restore cannot obtain the required current suppression state
- **WHEN** the application attempts to publish the restored workspace
- **THEN** publication is blocked with a specific prerequisite failure instead of making the old payload queryable.

### Requirement: Resumable idempotent retention execution

The system SHALL persist retention operation identity, barrier state, per-location progress, and verification outcomes. Repeated commands and retries MUST be idempotent. Crashes, cleanup failures, and cancellation MUST NOT remove a committed barrier; lifting suppression requires a distinct authorized decision.

#### Scenario: Cleanup restarts after an interruption

- **GIVEN** a retention job committed its barrier and purged some locations before a crash
- **WHEN** the same command is retried and execution resumes
- **THEN** it returns the existing operation, safely skips or rechecks completed work, continues pending cleanup, and never restores the withdrawn payload.

### Requirement: Minimal safe retention audit

The system SHALL retain only the audit and suppression metadata allowed by the recorded policy, and SHALL include that retention in the impact plan. Progress, diagnostics, and audit output MUST NOT copy forgotten source text, quotations, or forbidden semantic payloads into new records.

#### Scenario: A purge error includes a source excerpt

- **GIVEN** a storage adapter failure contains an excerpt of the targeted source in its raw error message
- **WHEN** the coordinator records and exposes the failure
- **THEN** it records safe operation and error identifiers without retaining or returning the excerpt.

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
