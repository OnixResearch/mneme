# Prolog reasoning

## ADDED Requirements

### Requirement: Explicit bounded query modes

The adapter SHALL require a declared `GroundTest`, `FindOne`, `Enumerate`, or
`Collect` mode. Each mode MUST return its corresponding typed result and MUST
keep operation completion, execution status, and exhaustiveness distinct.

#### Scenario: Test a ground goal

- **GIVEN** a ground goal over a complete authorized image
- **WHEN** the caller requests `GroundTest`
- **THEN** a qualifying proof returns true, completed exhaustive failure returns false, and incomplete coverage returns unknown rather than an absence proof.

#### Scenario: Find a qualifying binding

- **GIVEN** the first generated candidate fails a later eligibility condition
- **WHEN** the caller requests `FindOne`
- **THEN** search evaluates the complete goal and returns the first candidate satisfying every condition; a found result is not reported as exhaustive enumeration.

#### Scenario: Distinguish enumeration from collection

- **GIVEN** ordered rules produce repeated derivations for one binding and another distinct binding
- **WHEN** the caller requests `Enumerate` or `Collect`
- **THEN** enumeration retains derivation rows, collection deduplicates exact bindings in first-occurrence order, and duplicate derivations do not increase independent support.

### Requirement: Declared variables and lossless bound readback

Goal variables SHALL be named and declared exactly once with an output or local role. The adapter MUST reject undeclared, unused, invalid, or unexpected variables and MUST return only declared output bindings as finite typed values.

#### Scenario: Use a local join variable

- **GIVEN** a goal has one output and one declared local variable
- **WHEN** search returns a binding
- **THEN** the local variable participates in the full join but is absent from output readback.

#### Scenario: Reject crossed or malformed output

- **GIVEN** worker output has a missing/crossed identity frame, unknown variable, malformed value, invalid encoding, or unsupported term
- **WHEN** the host validates readback
- **THEN** no binding is admitted and the result records failed or invalid readback without manufacturing a negative answer.

### Requirement: Truthful bounded result caps

Enumeration SHALL cap derivation rows; collection SHALL cap distinct bindings. A result at exactly its cap MUST be exhaustive only after a valid exhausted terminal observation. A further row or binding, timeout, cancellation, output limit, or incomplete coverage MUST remain non-exhaustive.

#### Scenario: Exactly-full and over-cap results

- **GIVEN** one corpus ends at the result limit and another contains an additional qualifying result
- **WHEN** both are searched
- **THEN** the exhausted exact-limit corpus is complete, while the larger corpus is partial and does not imply uniqueness or exhaustion.

### Requirement: Identity-bound bounded worker protocol

Every response header, binding row, and terminal observation SHALL be bound to the host-derived request, semantic profile, ordered rule manifest, input order, immutable image, and query mode. The worker SHALL enforce solution and combined stdout/stderr byte bounds during production, observe wall-time and cancellation, and be reaped before its request is discarded.

#### Scenario: Stop a bounded response stream

- **GIVEN** a worker floods output or exceeds its solution bound while running
- **WHEN** cancellation, timeout, or a live limit is observed
- **THEN** the worker is terminated and reaped, the first applicable stop cause is preserved, captured output remains bounded, and a fresh request inherits no worker state.

### Requirement: Shared API operation and disabled behavior

The CLI and generic MCP command path SHALL call the same typed `reason.query` API operation and `ApiService` boundary. When the adapter is disabled, the request MUST report unavailable capability and ordinary memory operations MUST remain usable.

#### Scenario: Run through shared transports

- **GIVEN** a typed reasoning request reaches the API directly, through `mneme memory prove`, or through generic MCP command dispatch
- **WHEN** each request uses the same authorized scope and pinned image
- **THEN** the shared service returns the same mode and typed result semantics without changing canonical state or bypassing `PlanRegistry`.
