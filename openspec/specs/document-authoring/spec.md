# document-authoring Specification

## Purpose
Provide faithful AsciiDoc source editing with stable entity bindings, reproducible previews, and evidence references to exact committed document revisions.

## Requirements

### Requirement: Stable document identity and explicit entity binding

The system SHALL identify documents independently of paths, titles, and hashes. A reserved literal `entity-id` header attribute SHALL bind a document only to an existing authorized entity. Duplicate, conflicting, conditional, substituted, or invalid bindings MUST reject the candidate without changing the committed document.

#### Scenario: Rename a bound document

- **GIVEN** a committed document bound to an entity
- **WHEN** an authorized move operation changes its path
- **THEN** the document and entity IDs remain unchanged and existing revision-bound references remain resolvable.

#### Scenario: Conflicting binding import

- **GIVEN** a document candidate containing conflicting `entity-id` declarations
- **WHEN** the candidate is validated
- **THEN** validation reports the binding conflict and the previous committed revision remains authoritative.

### Requirement: Exact source revisions and explicit draft state

The system SHALL capture exact supported source bytes and their hash for accepted document revisions and retain them under policy. Pruning or erasure SHALL produce an explicit unavailable-source state. External edits SHALL become import candidates. Draft previews MUST identify their candidate and base revision; failed validation MUST leave the last committed snapshot available.

#### Scenario: Invalid external edit

- **GIVEN** an accepted document and an externally edited working file
- **WHEN** importing the edit fails validation
- **THEN** the system reports the candidate diagnostics and queries continue to read the exact prior committed source.

### Requirement: Single authority for entity metadata

The system SHALL commit entity property edits to structured records. Generated metadata displays MUST be identified as projections. A property-only edit MUST preserve document source bytes; changes to an entity binding or prose MUST be explicit source mutations rather than incidental AST serialization.

#### Scenario: Change a property from the document view

- **GIVEN** a bound document with retained formatting and an entity property panel
- **WHEN** an authorized user changes an entity property
- **THEN** the property revision changes while the document source hash and bytes remain unchanged.

### Requirement: Bounded and revisioned include resolution

The system SHALL resolve includes only within authorized local allowlists and explicit depth, input-count, byte, and time limits. It MUST reject remote targets, path escapes, cycles, and missing required sources. A preview SHALL identify dependency revisions and rendering configuration, and obey current authorization/erasure gates even for historical inputs and caches.

#### Scenario: Include escapes the workspace

- **GIVEN** a directive whose canonical target lies outside an allowed root, including through a symlink
- **WHEN** the document is processed
- **THEN** the include is rejected with a source-local diagnostic and no outside content is read or disclosed.

#### Scenario: Historical include preview

- **GIVEN** a committed document whose included file has since changed
- **WHEN** that committed revision is previewed
- **THEN** the preview uses its pinned retained dependency revision while current policy permits it, and reports unavailable inputs instead of using a suppressed cache or the current working file.

### Requirement: Restricted and sanitized preview

The system SHALL render previews without automatic network fetching or unregistered executable extensions. It MUST sanitize active HTML, unsafe URLs, and unauthorized asset references. Preview artifacts SHALL identify the source or candidate revision and processor/configuration versions.

#### Scenario: Active content in prose

- **GIVEN** imported prose containing script passthrough, event handlers, and an unsafe URL
- **WHEN** a preview is displayed
- **THEN** those constructs cannot execute, navigate automatically, or fetch resources.

#### Scenario: Unregistered custom macro

- **GIVEN** a document using a custom macro outside the configured allowlist
- **WHEN** rendering is requested
- **THEN** the macro is not executed and the preview reports the unsupported construct.

### Requirement: Evidence refers to exact source revisions

The system SHALL attach evidence locations to a stable document ID, exact retained revision/hash, and validated source byte range. Included excerpts SHALL refer to their originating source. Missing or ambiguous mappings MUST be explicit; current text MUST NOT silently substitute for unavailable historical evidence.

#### Scenario: Heading and body change after citation

- **GIVEN** evidence referencing a source span in a retained revision
- **WHEN** a later edit changes its heading and body
- **THEN** opening the evidence displays the original revision and span rather than an offset in the new text.

#### Scenario: Source revision is unavailable

- **GIVEN** an evidence reference whose source revision has been erased or is inaccessible
- **WHEN** an explanation requests its excerpt
- **THEN** the result reports the unavailability and supplies no invented or replacement quotation.

### Requirement: Extraction preserves provenance and claim status

The system SHALL distinguish source observations, extraction proposals, and accepted assertions. Extraction from configured rendering SHALL record that configuration and source ancestry. Generated metadata and repeated includes MUST NOT create independent corroborating evidence or accepted facts automatically.

#### Scenario: Repeated included statement

- **GIVEN** one source statement included in two documents and displayed in a generated metadata view
- **WHEN** extraction processes those displays
- **THEN** resulting proposals retain the original evidence ancestry and do not count the copies as independent support.

### Requirement: Document mutations use recoverable commits

The system SHALL apply document mutations through the coordinator with base revisions and idempotency keys. Pre-commit stale candidates MUST conflict. Post-commit publication recovery MUST preserve the accepted revision, create no duplicate commit, and check expected working bytes. Commitment and publication SHALL have distinct states; newly committed manifests MUST reference durable payloads.

#### Scenario: Interrupted staging before commitment

- **GIVEN** a save staged before manifest commitment and a different command has since committed a newer revision
- **WHEN** the uncommitted candidate resumes validation
- **THEN** the coordinator reports a stale-base conflict, preserves the newer revision, and retains or cleans uncommitted staging data under its recovery protocol.

#### Scenario: Interrupted publication after commitment

- **GIVEN** a document revision is committed with pending publication and its working file has been externally changed
- **WHEN** recovery resumes that publication intent
- **THEN** it preserves the accepted revision, creates no duplicate commit, detects the unexpected working bytes, and reports divergence without overwriting them.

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
