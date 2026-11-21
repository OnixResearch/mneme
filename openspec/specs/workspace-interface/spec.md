# workspace-interface Specification

## Purpose
Provide a local human interface for faithful prose editing, typed property changes, bounded relational views, and inspection of agent memory evidence and task state.

## Requirements

### Requirement: Source editor and preview distinguish drafts from commits

The interface SHALL provide source editing and sanitized preview with explicit draft/candidate and committed revision labels. Pre-commit failure MUST preserve recoverable drafts and the prior accepted revision. Post-commit publication failure MUST show the accepted revision separately from pending/failed file publication without implying rollback. Preview MUST obey document-authoring restrictions.

#### Scenario: Preview an invalid draft

- **GIVEN** unsaved source edits that fail include or syntax validation
- **WHEN** the user requests preview or save
- **THEN** the interface retains the draft, shows its diagnostics and identity, and keeps committed views on their accepted revision.

#### Scenario: Reopen after an interrupted edit

- **GIVEN** a recoverable draft existed before application interruption
- **WHEN** the workspace is reopened
- **THEN** the draft and its base revision are available for review without being automatically presented as committed prose.

### Requirement: Properties have explicit editing authority

The interface SHALL edit entity properties through typed validated commands and show generated metadata as read-only projections. Property-only edits MUST preserve document source bytes. Binding changes SHALL be explicit source operations, and unsupported values MUST NOT be silently coerced to an editable string.

#### Scenario: Edit a property beside a document

- **GIVEN** a bound document with a structured property inspector
- **WHEN** the user commits a property change
- **THEN** the canonical property changes through the core API while document-body bytes remain unchanged.

### Requirement: Mutations preserve intent and surface conflicts

Every UI mutation SHALL use the shared validated API with a stable idempotency key and required base revision. Retrying the same intent MUST NOT create another mutation. A stale-base conflict SHALL preserve the local edit and present reconciliation without silently overwriting the committed value.

#### Scenario: Save loses its response

- **GIVEN** a save was committed but the UI did not receive its response
- **WHEN** the UI reconnects and retries that intent
- **THEN** it uses the same idempotency key and displays the existing commit outcome without creating another revision for the same mutation.

### Requirement: UI intents revalidate canonical authority

The interface SHALL derive component state from authorized application snapshots and translate typed UI intents through the canonical command owner. Component IDs MUST NOT be treated as canonical entity IDs solely because backing values match. Current revision, scope, capabilities and erasure/access generations MUST be revalidated before a mutation or effect.

#### Scenario: Act on a stale component projection

- **GIVEN** a component selection came from an older revision before a scope or erasure generation change
- **WHEN** that selection produces an edit intent
- **THEN** the application revalidates current authority and rejects an ineligible intent without a canonical mutation or host effect.

#### Scenario: Equal values belong to different identity domains

- **GIVEN** a component key and an unrelated entity ID have the same serialized value
- **WHEN** an interaction is translated into a command
- **THEN** the application uses the explicit snapshot binding rather than treating the equal value as authorization to act on that entity.

### Requirement: Views respect revision and current access policy

Views SHALL identify their data revision, scope, schema/rule/index versions, and current authorization/erasure generation. Related panels MUST use one revision or explicitly mark differences. Historical views and cached content MUST remain subject to current access and suppression gates before redisplay.

#### Scenario: Erasure while a historical view is open

- **GIVEN** a historical source and graph result are cached in an open workspace
- **WHEN** an erasure or authorization generation change suppresses part of that content
- **THEN** affected content is invalidated and cannot be redisplayed from the old cache; the interface shows an appropriate unavailable state.

### Requirement: Tables distinguish authored and derived values

Tables SHALL expose stable row identities, bounded filtering/sorting/paging, and coverage. A cell SHALL be editable only through an explicit schema-to-command mapping for an authored property. Computed cells MUST remain read-only and provide an explanation or route to editable premises.

#### Scenario: Inspect a computed table cell

- **GIVEN** a table contains a value derived by a rule and only a bounded subset of matching rows
- **WHEN** the user selects the value or changes sorting
- **THEN** the interface offers its derivation, prevents direct mutation, and identifies whether ordering covers only loaded rows or the full query result.

### Requirement: Graphs are bounded provenance views

Graphs SHALL identify revision, scope, node/edge/depth limits, and result coverage. Node selection SHALL open the associated entity and edge selection SHALL expose available provenance. Omitted nodes or edges MUST NOT be presented as evidence of nonexistence.

#### Scenario: Expand a graph at its limit

- **GIVEN** a graph expansion has reached its configured node or depth limit
- **WHEN** the bounded subgraph is displayed
- **THEN** the interface reports the limit and incomplete coverage without labeling omitted relationships as absent.

### Requirement: Evidence and claim status remain inspectable

The interface SHALL distinguish claim states, valid time, recorded time, derivation support, and exact permitted sources. It MUST distinguish raw-source pruning with a retained claim from assertion retraction and explicit forget. Unavailable evidence SHALL be explicit and copied evidence MUST NOT appear as independent corroboration.

#### Scenario: Open a historical claim's evidence

- **GIVEN** a claim refers to an older retained source span
- **WHEN** the user opens its evidence
- **THEN** the interface displays that exact source revision and span with its claim status and time semantics.

#### Scenario: Evidence is no longer available

- **GIVEN** a displayed claim has a source that is erased or outside current permission
- **WHEN** the evidence inspector loads
- **THEN** it reports the permitted unavailable state without inventing text, substituting the current document, or revealing unauthorized details.

### Requirement: Proposals and task checkpoints are not completed work

Proposal views SHALL show changes, evidence, base revision, and validation before an explicit accept/reject command. Task views SHALL distinguish intentions, attempts, observations, verified outcomes, and uncertainties. Opening or resuming either view MUST NOT execute external actions or accept proposed assertions.

#### Scenario: Inspect a proposed change

- **GIVEN** an unaccepted proposal with a stated base revision
- **WHEN** a user opens its details
- **THEN** its changes and evidence are visible while the canonical workspace remains unchanged.

#### Scenario: Resume an unresolved action

- **GIVEN** a task checkpoint records an attempted action with no verified outcome
- **WHEN** its resume view is opened
- **THEN** the unresolved outcome and relevant preconditions are displayed and the action is not rerun.

### Requirement: Execution status is separate from result coverage

The interface SHALL display complete, partial, timeout, cancelled, or failed execution status and separate coverage for query results. It MUST provide cancellation for long operations and ignore superseded responses. A complete top-k query MUST NOT appear to enumerate all matching facts.

#### Scenario: A late timed-out query returns

- **GIVEN** a user replaced a long-running query with a newer query
- **WHEN** the earlier query returns a timed-out partial result
- **THEN** it does not replace the newer view, and any retained result is labeled with its own status, coverage, and revision.

#### Scenario: Stop a dispatched web clip before it commits

- **GIVEN** the desktop is fetching a page for a new note
- **WHEN** the reader cancels before the command starts its commit
- **THEN** it stops the fetch worker, imports no note, and keeps the command slot occupied until the worker answers
- **AND** a stop requested after the commit boundary names the command and does not interrupt its write

### Requirement: Core interactions are accessible without color or pointer

The interface SHALL support keyboard operation, meaningful labels, visible focus, and a return path from evidence to its originating result. Claim states, conflicts, pending edits, and incomplete results MUST have textual indicators rather than relying only on color.

#### Scenario: Navigate from a result to evidence and back

- **GIVEN** a keyboard user focused on a result with partial coverage
- **WHEN** they open its evidence and return
- **THEN** focus returns to the originating result and the coverage and claim-state labels remain available as text.
