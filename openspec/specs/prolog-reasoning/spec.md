# prolog-reasoning Specification

## Purpose
Provide optional bounded goal and plan search over pinned authorized facts while exposing conditional support, incomplete outcomes, and separately accepted proposals.

## Requirements

### Requirement: Optional conformant capability

Prolog SHALL be optional and disabled until an engine profile passes conformance gates. Capability metadata MUST declare supported features and limits. An unavailable or unsupported request MUST return an explicit capability result without preventing ordinary memory operations; tabling or other engine features MUST NOT be assumed.

#### Scenario: Prolog is disabled

- GIVEN a workspace with no enabled Prolog adapter
- WHEN a caller requests a Prolog plan and then performs ordinary recall
- THEN the plan request reports unavailable capability and recall remains usable.

### Requirement: Immutable scoped input image

The adapter SHALL load authorized canonical facts and selected Datalog results from one matching revision/scope before search. It MUST retain schema/rule/build versions, coverage, and current authorization/retention barriers. Request-local assumptions MUST be identified separately from accepted facts.

#### Scenario: Selected Datalog facts have a different revision

- GIVEN canonical facts at one revision and selected Datalog results at another
- WHEN the input image is validated
- THEN the request is rejected or rebuilt coherently before search and no mixed-context solution is returned.

### Requirement: Restricted rules and finite terms

The adapter SHALL execute only validated goals and rule profiles with permitted pure operations. External effects, unapproved code loading, and persistent mutations MUST be unavailable. Input/output terms MUST satisfy explicit type, depth, size, and acyclicity limits; unsupported terms MUST fail without fabricated conversion.

#### Scenario: A rule attempts an external effect

- GIVEN a rule bundle containing a file operation, process launch, or unapproved directive
- WHEN registration or execution validation runs
- THEN the operation is rejected and no external or canonical effect occurs.

#### Scenario: A solution contains a cyclic term

- GIVEN an engine result outside the supported finite term profile
- WHEN the host serializes the result
- THEN it reports a bounded serialization failure without recursive host failure or silently altered bindings.

### Requirement: Bounded isolated execution

The adapter SHALL enforce time, memory, work, solution, and output limits through a containment mechanism that preserves workspace responsiveness. Timeout or cancellation MUST terminate or reset affected work before reuse. Status MUST distinguish complete, partial, timeout, cancelled, and failed outcomes.

#### Scenario: A query does not terminate

- GIVEN a recursive query that exceeds its configured budget
- WHEN the limit is reached
- THEN the worker is interrupted or terminated, the response reports timeout, and independent recall and commit operations remain available.

### Requirement: Qualified partial solution sets

A result SHALL identify search exhaustiveness, input coverage, context, and consumed limits separately from execution status. Early solutions MAY be returned only after individual serialization and support checks. A limit reached without proven exhaustion MUST yield a non-exhaustive result and MUST NOT imply no further solutions.

#### Scenario: A solution limit is reached

- GIVEN a query with more potential solutions than its configured result budget
- WHEN the budget is reached
- THEN validated early solutions may be returned with partial status and unknown remaining solutions, not an exhaustive answer.

### Requirement: Guarded negative reasoning

Negation-as-failure and absence-sensitive aggregates SHALL require complete declared input relations and completed subgoal search at the pinned context. Timeout, partial input, unsupported non-ground goals, or search pruning MUST NOT establish a negative conclusion. Unsupported negative features MUST fail explicitly.

#### Scenario: A negated subgoal times out

- GIVEN a supported negative query whose inner search does not finish
- WHEN the subgoal reaches its limit
- THEN the result is unknown/incomplete or rejected and the outer negation does not succeed from the timeout.

### Requirement: Conditional proof and assumption provenance

Each supported solution SHALL name all premises used, rule versions, assumptions, temporal parameters, revision/scope, and source availability. It MUST preserve independent support and shared ancestry. Missing support instrumentation MUST produce an uncertified hypothesis. Byte pruning alone MUST NOT retract eligible premises, and logical success MUST NOT imply unconditional source truth.

#### Scenario: A solution depends on a hypothetical assumption

- GIVEN accepted facts plus an explicitly hypothetical dependency
- WHEN the query derives a solution using that dependency
- THEN the solution identifies the assumption and remains conditional rather than becoming an accepted fact.

#### Scenario: An engine cannot provide a complete premise certificate

- GIVEN a returned binding with incomplete proof instrumentation
- WHEN the result is mapped to the application contract
- THEN it is labeled uncertified and cannot enter the supported-assertion acceptance path.

### Requirement: Plans and changes are proposals

The adapter SHALL return plans and fact changes as typed proposals with preconditions, assumptions, evidence, and expected effects. It MUST NOT execute tools, apply effects, or directly commit canonical facts. Executable acceptance and action authorization MUST use separate ordinary command paths.

#### Scenario: A successful plan contains a file modification

- GIVEN a plan whose proposed action would modify a document
- WHEN plan search returns successfully
- THEN the response contains a reviewable action proposal and the document remains unchanged.

### Requirement: Revalidate proposals and current eligibility

Proposal acceptance SHALL check expected revisions, current scope, source eligibility, rules, preconditions, and idempotency through the coordinator. In-flight results MUST recheck authorization/retention barriers before delivery. Changed evidence or stale plans MUST produce explicit conflict or invalidation rather than silent acceptance.

#### Scenario: A plan precondition changes before acceptance

- GIVEN a plan generated from an earlier workspace revision
- WHEN a precondition changes or supporting evidence is explicitly forgotten before acceptance
- THEN acceptance fails with the relevant conflict and no plan effect is applied.

### Requirement: No automatic cross-engine feedback

Prolog SHALL consume only preloaded immutable Datalog results and MUST NOT call Datalog during search or modify active engine facts. Datalog MUST NOT call Prolog. Prolog outputs MUST remain proposals until explicitly accepted into a later canonical revision, without triggering an automatic query/acceptance feedback cycle.

#### Scenario: A rule requests a cross-engine callback

- GIVEN a rule that attempts to invoke Datalog and reinsert its own Prolog outputs during the active search
- WHEN the request is validated
- THEN the callback and reinsertion are rejected and no cross-engine fixed point or canonical mutation occurs.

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
