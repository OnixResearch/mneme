# workspace-transactions Specification

## Purpose
Provide consistent committed workspace snapshots and recoverable mutations across authored files, typed records, and rebuildable derived indexes.

## Requirements

### Requirement: Complete immutable committed revisions

A committed workspace revision MUST identify all included record revisions, source bindings, and exact retained payload hashes. A revision SHALL become visible only when referenced payloads are durably available and validated. Queries MUST resolve data from one pinned committed revision rather than mixing live files and unrelated record versions.

#### Scenario: Reader remains consistent during a commit

- **GIVEN** a reader pinned to revision R while a new command commits R+1
- **WHEN** the reader resolves document text and its metadata
- **THEN** both resolve from R and neither is silently substituted from R+1 or a working file.

### Requirement: Serialized conditional mutation

Every mutation MUST pass through the validated command coordinator with actor/scope context and a base revision. The coordinator SHALL serialize commitment and validate the entire batch before a compare-and-swap update. Stale bases, unauthorized changes, and invalid references MUST fail without a partial committed batch.

#### Scenario: Two edits share the same base

- **GIVEN** two distinct commands based on revision R
- **WHEN** one commits first
- **THEN** the second reports a base-revision conflict and does not silently replace the first command's changes.

### Requirement: Scoped idempotent mutation retries

Mutation idempotency keys MUST be bound to actor, scope, and normalized payload identity. Repeating the same command SHALL return its recorded outcome without another logical mutation. Reusing the key for a different payload MUST fail. Outcomes MUST survive coordinator restart.

#### Scenario: Response is lost after commitment

- **GIVEN** a command committed but its response was not received
- **WHEN** the caller retries the identical command and key after restart
- **THEN** the coordinator returns the original committed revision and current publication state without a duplicate commit.

#### Scenario: Key is reused with changed content

- **WHEN** a caller submits a different payload under an existing scoped idempotency key
- **THEN** the coordinator returns an idempotency conflict and preserves the original outcome.

### Requirement: Recoverable source-file publication

Commands changing working files MUST use durable staged payloads and recoverable publication intents. Commitment and publication SHALL have distinct observable states. Recovery MUST preserve the committed manifest, avoid duplicate mutations, and distinguish pre-commit staging from post-commit pending publication. No filesystem-plus-database atomicity SHALL be implied.

#### Scenario: Crash occurs before manifest commitment

- **WHEN** the process stops after staging payloads but before committing their manifest
- **THEN** the previous revision remains authoritative and recovery treats the staged payloads as uncommitted work.

#### Scenario: Crash occurs after commitment before file publication

- **WHEN** a committed revision has unfinished file-publication intents
- **THEN** queries can use its retained committed payloads and recovery resumes or reports those intents without creating another revision.

### Requirement: External edits cannot be silently overwritten

File publication MUST verify the expected previous working-file identity. A differing external edit SHALL be retained as a divergent candidate and MUST NOT be overwritten automatically. External changes SHALL enter normal validation before becoming committed snapshot data; invalid or stale candidates MUST leave the last-known-good revision available.

#### Scenario: User edits while publication is pending

- **GIVEN** a publication intent expects file hash H
- **WHEN** the working file has changed to a different uncommitted hash
- **THEN** publication reports divergence, preserves the user's bytes, and retains the intended committed payload separately.

#### Scenario: External import candidate is invalid

- **WHEN** an externally edited file fails binding or document validation
- **THEN** the importer exposes diagnostics and queries continue to use the prior committed source revision.

### Requirement: Structured metadata has one authority

Entity metadata MUST be authoritative in structured records. Source entity-ID markers SHALL bind prose to that identity and conflicting bindings MUST be rejected. Metadata-only mutations MUST preserve authored source-body bytes unless an explicit localized source-edit operation is included.

#### Scenario: Source binding conflicts with an existing entity binding

- **WHEN** an import claims an entity identity already bound incompatibly in the proposed revision
- **THEN** the batch fails with a binding conflict and does not merge or reassign entities implicitly.

#### Scenario: Property edit preserves prose

- **WHEN** a structured entity property changes without a source-edit operation
- **THEN** the committed AsciiDoc body bytes and their raw-byte digest remain unchanged.

### Requirement: Versioned rebuildable projection boundaries

Derived projections MUST declare their workspace revision, schema/rule/index versions, and authorized scope. A consumer SHALL reject an incompatible projection or choose an explicit compatible fallback. Recording memory and reading committed records MUST remain possible without optional logic or vector indexes.

#### Scenario: Available index is behind the requested revision

- **WHEN** the only index represents R and the request requires R+1
- **THEN** the consumer does not label R's results as R+1 and either uses a compatible fallback or returns an explicit unavailable/lag outcome.

### Requirement: Current eligibility applies to pinned snapshots

Historical and current reads MUST honor the current authorization and erasure generation. Readers and background writers SHALL recheck affected eligibility before publishing output or committing derived work. A newer barrier MUST prevent an affected stale result from being served or written back.

#### Scenario: Forget barrier arrives during a historical read

- **GIVEN** a read pinned to an older revision containing targeted evidence
- **WHEN** a newer erasure barrier becomes effective before response publication
- **THEN** the affected response is suppressed or recomputed without that evidence and cannot bypass the barrier by using the older revision.

### Requirement: Corrupt retained payloads fail explicitly

A missing or hash-invalid retained payload MUST cause an explicit integrity failure for affected reads and projections. The system SHALL distinguish integrity failure from policy-driven unavailability and MUST NOT substitute empty content, unrelated revisions, or a successful empty result.

#### Scenario: A committed source blob is corrupted

- **WHEN** a retained source fails its committed hash check
- **THEN** the affected read identifies an integrity failure and does not return success with empty or replacement source text.

### Requirement: Bounded complete retained histories

Retained-history materialization SHALL admit at most one million eligible record revisions and SHALL enforce that bound before decoding or retaining a revision beyond it. Exceeding the bound MUST return an explicit history-limit refusal, not a successful truncated map, empty answer or unexplained completeness claim. Current suppression and payload-integrity checks SHALL continue to apply to every admitted entry.

#### Scenario: A retained history exceeds the admitted entry bound

- **WHEN** another eligible revision would exceed the history bound
- **THEN** loading stops before that revision's payload is decoded and returns an explicit refusal without a partial history result.

#### Scenario: A payload within the exact bound is missing

- **WHEN** a history fits the admitted bound but requires a missing or corrupt payload
- **THEN** it reports the existing integrity or current-barrier outcome rather than hiding the defect as a history-limit refusal.
