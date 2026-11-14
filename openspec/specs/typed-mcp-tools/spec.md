# typed-mcp-tools Specification

## Purpose
Expose the shared agent API through discoverable, versioned, operation-specific local MCP tools without changing API authorization, execution, or lifecycle behavior.

## Requirements

### Requirement: Versioned typed MCP discovery

The MCP server SHALL advertise operation-specific tools with a required contract version and strict argument schema. Unsupported versions and fields MUST return structured diagnostics, while the generic command and image tools remain available.

#### Scenario: Discover and call a typed read

- **GIVEN** a local MCP client lists tools
- **WHEN** it calls version 1 of recall, explain, resume, or proposal inspection with declared fields
- **THEN** it can make the typed call without constructing a full tagged command envelope and receives the shared API result.

#### Scenario: Reject an unsupported field or version

- **GIVEN** a typed request uses an unknown field, malformed argument, or unsupported contract version
- **WHEN** the MCP server handles it
- **THEN** it returns a field-addressed invalid-input or unsupported-version result, performs no operation, and writes no non-protocol bytes to stdout.

#### Scenario: Select host-configured semantic recall

- **GIVEN** the host may or may not have a semantic backend configured
- **WHEN** a typed recall explicitly selects `semantic`
- **THEN** the wrapper forwards only that mode selection; the shared capability and recall result report availability, and unavailable mode fallback/refusal follows the shared API policy without accepting model configuration over MCP.

### Requirement: Shared semantics and authority

Each typed tool SHALL construct one validated shared `ApiCommand` and execute it through `ApiService`. Caller scope labels MUST NOT grant access, and the tool MUST preserve API authorization order, result metadata, conflicts, omission status and retention barriers.

#### Scenario: Cross-scope recall

- **GIVEN** a local session authorizes only `project:cedar`
- **WHEN** a typed recall requests `project:birch`
- **THEN** the shared API denies it before content or receipt lookup and returns no foreign result context.

#### Scenario: Equivalent recall outcome

- **GIVEN** equivalent direct API, CLI, generic MCP and typed MCP recall requests at one workspace revision
- **WHEN** the requests execute
- **THEN** outcomes, revisions, citations, coverage, omissions and byte budgets match.

### Requirement: Lossless Preserves arguments

Record operands, source bytes and digest selectors SHALL use the exact supported tagged-value mapping. The typed adapter MUST NOT coerce symbols, strings, sets, dictionary keys, bytes or arbitrary-precision integers through lossy ordinary JSON values.

#### Scenario: Record exact tagged values

- **GIVEN** a version-1 record request containing a tagged large integer, byte string, set, symbol and string
- **WHEN** the shared service validates and commits it
- **THEN** the exact values reach the service or a precise unsupported/invalid-input diagnostic is returned.

### Requirement: Explicit mutation and read-only behavior

Mutation wrappers SHALL preserve shared idempotency-key replay and base-revision conflict behavior. Record MUST NOT accept proposals; acceptance MUST remain explicit. Resume and proposal inspection MUST remain read-only, and forget MUST return the shared retention receipt and suppress forgotten historical reads.

#### Scenario: Replay and changed-content conflict

- **GIVEN** a mutation is retried with the same scoped key and then reused with changed content or a stale base
- **WHEN** each request reaches the API service
- **THEN** the exact retry returns the original outcome and changed content or stale base conflicts without a second mutation.

#### Scenario: Record does not promote

- **GIVEN** a proposed assertion is included in a typed record request
- **WHEN** the request commits
- **THEN** proposal inspection still reports it as proposed until a separate explicit accept request succeeds.

#### Scenario: Read-only tools and forget barrier

- **GIVEN** a caller inspects a checkpoint/proposal or later forgets a retained target
- **WHEN** resume/proposal inspection or a pinned historical recall follows
- **THEN** read-only calls leave the workspace revision unchanged and the current forget barrier prevents the stale result.
