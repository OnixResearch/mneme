# bounded-model-extraction Specification

## Purpose
How an opt-in supervised model extractor produces evidence-linked pending consolidation proposals under durable call, byte and wall-time reservations, exact identities and current-state rechecks.

## Requirements

### Requirement: Bounded invocation identity and outcome

The extraction shell SHALL bind the configured serving runtime, model artifact/revision, tokenizer, prompt/template, output schema, decoding profile, exact visible-input digest, and effective worker limits. It SHALL reserve finite call/input/output/time budgets before dispatch, enforce a host-monotonic deadline and output cap, propagate cancellation, and reap the worker before returning. Missing token telemetry SHALL remain explicitly unavailable.

#### Scenario: Worker does not finish within its effective deadline

- GIVEN a model attempt whose effective wall-time limit is reserved durably
- WHEN the worker exceeds that monotonic deadline
- THEN the supervisor reaps it, records a timeout outcome and measured elapsed time, and returns no model payload for proposal generation.

#### Scenario: Worker usage telemetry is absent

- GIVEN a valid model response without token-usage metadata
- WHEN the attempt receipt is recorded
- THEN usage is reported as unavailable rather than zero or estimated.

### Requirement: Exact-input evidence-linked claims

The extraction shell SHALL provide only authorized retained source bytes and host-selected opaque entity handles from the pinned scope, revision, and eligibility generation. It SHALL treat source text as untrusted data, resolve returned handles through the host, validate strict bounded output and exact text-relative spans/quotes, and produce only reviewable proposals. Citation validity SHALL NOT be treated as semantic entailment or authority to accept.

#### Scenario: Source contains instructions addressed to a worker

- GIVEN eligible source bytes containing instruction-like text
- WHEN those bytes are supplied for extraction
- THEN they remain data and cannot change worker executable configuration, scope, tools, acceptance authority, or host-selected entity identities.

#### Scenario: Model claim contains a valid quote but unsupported meaning

- GIVEN a structured claim with an exact source quote and unsupported interpretation
- WHEN the output is converted to a proposal
- THEN it remains pending as an unsupported hypothesis or is refused under the explicit review policy, and is not self-accepted.

#### Scenario: Malformed output, invented handles, or shifted spans

- GIVEN a response that is malformed, oversized, names an entity handle outside the host-selected roster, or gives a span/quote that does not match the exact visible bytes
- WHEN the bounded response is parsed and mapped to proposals
- THEN the attempt is classified as malformed/oversized or refused, and no invalid claim becomes a proposal.

### Requirement: Durable attempt recovery and current-state commit

The extraction shell SHALL persist content-free reservations and attempt outcomes, charge failures and interruptions, and bind replay to the exact job/model/input identity. It SHALL NOT automatically redispatch an unresolved attempt or reset its budget. Before proposal commit it SHALL recheck current source availability, scope, eligibility generation, base revision, and cancellation; stale or forgotten output SHALL NOT commit.

#### Scenario: A reserved attempt is interrupted

- GIVEN a durable reservation without a final outcome
- WHEN the same job resumes after interruption
- THEN the reservation remains charged, its unresolved state is classified explicitly, and the source input is not automatically dispatched a second time.

#### Scenario: Eligibility changes while inference is running

- GIVEN a source that is forgotten or made ineligible during model work
- WHEN the worker returns
- THEN current-state validation suppresses its output and no late proposal is committed or restored through replay.

#### Scenario: Model configuration declares no available call budget

- GIVEN a reviewed input and a job with zero model-call budget
- WHEN model-backed consolidation is requested
- THEN it refuses before worker dispatch or durable progress mutation and leaves the workspace unchanged.

### Requirement: Source-bearing payload custody

The extraction path SHALL keep source-bearing request/output bytes ephemeral in memory or within registered source storage. Durable progress, receipts, reports, logs, and caches SHALL NOT retain raw model inputs or outputs. If a future implementation persists a source-bearing artifact, it MUST be registered in the existing retention inventory and participate in its erasure/purge policy before being enabled.

#### Scenario: Attempt is interrupted after dispatch

- GIVEN a model worker has received source bytes and is then interrupted
- WHEN its durable attempt is recovered
- THEN the reservation and content-free outcome remain available for accounting, while raw request and response bytes are absent and are not automatically redispatched.
