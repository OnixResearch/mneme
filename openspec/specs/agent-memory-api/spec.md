# agent-memory-api Specification

## Purpose
Expose durable agent memory through one validated local command/query API with scoped evidence, bounded recall, reliable retries, and explicit task outcomes.

## Requirements

### Requirement: One core API across local interfaces

The system SHALL route record, recall, explain, revise, resume, forget, and proposal operations through shared Rust validation and handlers. CLI and local stdio MCP adapters MUST preserve the same semantics. Unsupported operations or versions SHALL return structured errors without mutation.

#### Scenario: Equivalent CLI and MCP request

- **GIVEN** equivalent authorized requests at the same revision through CLI and local stdio MCP
- **WHEN** the shared core processes them
- **THEN** their semantic results and errors match, apart from transport framing and request identifiers.

### Requirement: Typed transport fidelity

The MCP adapter SHALL use the versioned tagged JSON mapping owned by typed-records. It MUST preserve every supported Preserves value distinction and reject malformed, ambiguous, or unsupported encodings before execution. Protocol stdout MUST contain only transport messages.

#### Scenario: Unsupported tagged value

- **GIVEN** an MCP command containing an unknown schema version or unsupported tagged value
- **WHEN** the adapter validates it
- **THEN** it returns a structured compatibility error, performs no mutation, and writes diagnostics only outside protocol stdout.

### Requirement: Authorization precedes retrieval and mutation

The system SHALL bind commands to an authenticated local principal and authorized scope before search, inference, cache/receipt access, and writes. Caller-provided labels MUST NOT grant permission. Results and caches SHALL retain scope and current authorization/erasure generation; historical reads MUST obey that gate and revalidate it before output.

#### Scenario: Recall requests another project's scope

- **GIVEN** a session authorized only for one project
- **WHEN** it requests recall or a cached receipt from another project
- **THEN** the request is denied before content search or receipt disclosure and no cross-scope content is returned.

### Requirement: Persistent idempotency and revision conflicts

Mutations SHALL use coordinator base revisions and scoped idempotency keys. Identical retries MUST return the existing operation receipt or original committed revision and current publication state without another mutation. Reused keys with changed content and new stale-base commands MUST conflict. Commitment and working-file publication MUST remain distinct.

#### Scenario: Commit response is lost

- **GIVEN** a record command committed successfully but its response was lost
- **WHEN** the authorized caller retries the identical command with the same key
- **THEN** the original committed revision and current publication state are returned and no duplicate episode, assertion, or transaction is created.

#### Scenario: Reused key or stale base

- **GIVEN** a previously used idempotency key or a workspace revision superseded by another commit
- **WHEN** a different payload reuses that key or a new mutation uses the stale base
- **THEN** the core returns a conflict and preserves the committed workspace.

### Requirement: Recording preserves interpretation status

The record and proposal operations SHALL distinguish captured episodes, observations, proposed assertions, hypotheses, and accepted assertions. Extracted text MUST NOT become accepted knowledge without an explicit validated acceptance transition. Retrieved text MUST remain data and MUST NOT alter execution policy or rule definitions.

#### Scenario: Episode contains an instruction-like assertion

- **GIVEN** a recorded tool result containing a claim and text instructing the agent to change its rules
- **WHEN** the episode is stored and recalled
- **THEN** it remains source data, any extracted claim retains its proposal status, and no rule or permission changes occur.

### Requirement: Bounded recall with explicit completeness

Recall SHALL enforce requested supported execution and context limits and return pinned revision, scope, schema/rule/index versions, provenance, budget use, execution status, and coverage. Status SHALL distinguish complete, partial, timeout, cancelled, and failed. Top-k, truncated, or incomplete results MUST NOT justify absence or falsehood.

#### Scenario: Recall reaches its limit

- **GIVEN** a recall request whose available evidence exceeds its context or execution budget
- **WHEN** the limit is reached
- **THEN** the response obeys the limit, identifies omitted coverage and the applicable status, and makes no unsupported absence claim.

#### Scenario: Optional retrieval component is unavailable

- **GIVEN** lexical retrieval is available but an optional vector index is not available at the pinned revision
- **WHEN** recall permits a lexical fallback
- **THEN** the response identifies the used components and coverage without silently mixing vector results from another revision.

### Requirement: Explain returns traceable support

Explain SHALL return authorized premises, rule versions, evaluation revision/scope, and exact available source locations. It MUST preserve independent support while deduplicating shared ancestry. It SHALL distinguish raw-source pruning, assertion retraction, and explicit forget; unavailable sources MUST NOT yield invented excerpts or new corroboration.

#### Scenario: Multiple copies share one source

- **GIVEN** a claim supported by an original episode and two summaries copied from it
- **WHEN** explain is requested
- **THEN** the shared ancestry is visible and the copies do not count as three independent observations.

### Requirement: Revision operations express claim transitions

Revise SHALL express correction, supersession, dispute, or retraction explicitly, preserving valid-time and recorded-time distinctions. It MUST NOT silently overwrite historical evidence or physically erase sources. Erasure SHALL use the forget lifecycle.

#### Scenario: Correct a current preference

- **GIVEN** an accepted preference with historical validity
- **WHEN** an authorized correction is committed with a new validity interval
- **THEN** current recall selects the applicable correction and historical recall can still identify the earlier statement when retention permits.

### Requirement: Resume distinguishes plans from outcomes

Resume SHALL be read-only and return authorized task objectives, intended steps, pending proposals, attempts, observations, verified outcomes, uncertainties, and preconditions at a pinned revision. It MUST NOT execute a stored plan, repeat an external action, or infer completion solely from an intention or attempt.

#### Scenario: Crash after an uncertain external action

- **GIVEN** a checkpoint recording an attempted external action without a verified outcome
- **WHEN** an agent resumes the task after restart
- **THEN** the attempt remains unresolved, relevant preconditions are returned, and no external action is automatically rerun.

#### Scenario: Environment has changed

- **GIVEN** a checkpoint tied to an earlier environment observation
- **WHEN** resume identifies a newer conflicting observation
- **THEN** it reports the changed precondition and does not present the earlier procedure as currently verified.

### Requirement: Forget reports lifecycle progress truthfully

Forget SHALL delegate to the retention service and return a durable idempotent receipt distinguishing suppression, dependent invalidation, physical erasure, and replay prevention. It MUST disclose incomplete or unavailable backup/replica guarantees and MUST NOT equate a tombstone with completed physical deletion.

#### Scenario: Physical deletion is incomplete

- **GIVEN** a forget operation has suppressed retrieval but cannot confirm deletion from every relevant storage location
- **WHEN** its receipt is read or the request is retried
- **THEN** the same operation is reported with its remaining limitations and no false claim of complete erasure.
