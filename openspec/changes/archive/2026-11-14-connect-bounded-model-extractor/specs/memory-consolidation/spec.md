# memory-consolidation Specification Delta

## ADDED Requirements

### Requirement: Supervised opt-in model extraction

Consolidation MAY use a declared supervised model extractor for reviewed inputs. It MUST keep deterministic extraction as the default and MUST NOT attribute deterministic output to a model. A declared model that is unconfigured, mismatched or unavailable MUST produce an explicit unavailable/failed outcome and MUST NOT silently fall back to deterministic generation.

#### Scenario: Model runtime is unavailable

- GIVEN a job that declares a pinned model extractor but no matching supervised worker is available
- WHEN workspace consolidation runs
- THEN the job reports the model attempt unavailable and creates no deterministic output attributed to that model.

#### Scenario: Deterministic default remains usable

- GIVEN a job with no model extractor declaration
- WHEN workspace consolidation runs without any model runtime
- THEN it uses the existing deterministic generator and labels its output as deterministic.

### Requirement: Bounded, attributable model attempts

Each call MUST bind exact visible request, model artifact/revision, tokenizer, prompt/template, schema, decoding, adapter version and job. Before dispatch, finite call/input/output/wall-time budgets MUST be durably reserved. The host MUST enforce monotonic timeout, cancellation and output bounds, terminate/reap before return, measure elapsed time and request/output bytes, and mark missing usage unavailable, not zero. Retries MUST neither reset budgets nor automatically replay unresolved calls.

#### Scenario: Worker exceeds its deadline

- GIVEN a reserved model attempt whose worker exceeds its monotonic deadline
- WHEN the supervisor times out the attempt
- THEN it terminates/reaps the worker, records timeout and elapsed time, leaves no eligible proposal from that response, and prevents a late workspace commit.

#### Scenario: A job resumes after an interrupted attempt

- GIVEN a durable model reservation without a committed proposal result
- WHEN the same job resumes
- THEN it reconciles any already committed proposal identities and does not dispatch the unresolved input again or reset its budget.

### Requirement: Exact evidence-linked model proposals

Model output MUST be parsed under a bounded strict schema. Entity handles MUST resolve through the pinned Mneme view, and every citation MUST refer to the exact visible source revision with a valid byte span and matching quote. A valid citation MUST NOT itself establish semantic support or authorize acceptance. Uncertainty, temporal qualifiers, conflict and ancestry MUST remain explicit; unsupported interpretations MUST remain pending or be refused under the existing review policy.

#### Scenario: Output cites a middle source span

- GIVEN a model cites bytes in the middle of the exact source text
- WHEN the host validates the claim
- THEN it checks the quote against text-relative offsets and records the corresponding absolute source-byte span.

#### Scenario: Correct quote supports an unsupported interpretation

- GIVEN a model output whose quoted bytes are exact but whose interpretation is semantically unsupported
- WHEN consolidation creates the proposal
- THEN the proposal remains pending as an unsupported hypothesis and is not self-accepted.

#### Scenario: Model returns an unknown entity handle

- GIVEN a structured claim naming an entity handle absent from the host-selected roster
- WHEN output is parsed
- THEN the claim is rejected and no proposal is committed.

### Requirement: Current-state checks before model proposal commit

Consolidation MUST revalidate the current base, scope, eligibility generation, source revision and source availability after model work and before committing proposals. Forgetting, changed access, stale bases, cancellation or timeout MUST suppress affected output and MUST prevent a late commit. Durable progress and logs MUST NOT retain source-bearing model inputs or outputs outside registered memory/retention locations.

#### Scenario: Source is forgotten during inference

- GIVEN a model attempt over a retained source while a concurrent forget changes its eligibility
- WHEN the model returns
- THEN the attempt is suppressed during the current-state recheck and no stale proposal is committed or restored by resume.
