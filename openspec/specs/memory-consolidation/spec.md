# memory-consolidation Specification

## Purpose
Generate reviewable durable-memory proposals from bounded authorized evidence while preserving original sources, uncertainty, revision preconditions, and independent support.

## Requirements

### Requirement: Pinned authorized source batches

Consolidation SHALL identify its base revision, authorized scope, exact source revisions, policy/extractor configuration, and coverage. It MUST preserve recall limitations and MUST NOT infer absence, contradiction resolution, or cleanup from a source missing in partial or ranked retrieval.

#### Scenario: A supporting source is outside the retrieved top-k

- GIVEN an older assertion whose supporting episode is not returned by ranked recall
- WHEN consolidation reviews the returned candidates
- THEN it retains the recall limitation and does not propose retraction merely because that support was not retrieved.

### Requirement: Separate proposal generation and acceptance

Consolidation SHALL create typed proposals without directly changing accepted assertions, authored documents, or procedures. Acceptance MUST be a separate authorized command with explicit operations and resulting statuses. Job success alone MUST NOT authorize acceptance.

#### Scenario: Extract a new relationship

- GIVEN an episode containing a potential relationship
- WHEN the consolidation job completes
- THEN it creates a source-linked proposed relationship and leaves accepted canonical relationships unchanged until a separate acceptance succeeds.

### Requirement: Exact support and ancestry

Each supported proposal SHALL identify exact sources or derivation premises. Mechanical checks MUST validate source identity, spans, eligibility, and declared lineage without claiming semantic entailment. Model interpretations MUST record an attributed support-review or policy judgment. Shared ancestry MUST be deduplicated, independent support preserved, and rejected support MUST remain explicit.

#### Scenario: A model adds an unsupported detail

- GIVEN an extractor output with valid citation spans but a detail absent from the cited evidence
- WHEN an attributed review or support-assessment policy rejects the claimed semantic support
- THEN the detail is rejected or retained only as an unsupported hypothesis and cannot be accepted as a supported assertion through this path.

#### Scenario: Repeated summaries share an original episode

- GIVEN three summaries derived from one original episode
- WHEN consolidation proposes a merged summary
- THEN its ancestry identifies the common source and does not claim three independent supports.

### Requirement: Preserve temporal uncertainty

Consolidation SHALL preserve valid time separately from recorded time and retain explicit unknown/open bounds. It MUST NOT infer event time or supersession solely from ingestion order. Any proposed temporal interpretation MUST identify its supporting evidence.

#### Scenario: Consolidate an undated event

- GIVEN a newly imported episode describing an event without a known date
- WHEN consolidation proposes an event assertion
- THEN valid time remains unknown and recorded time reflects the import without being presented as the event date.

### Requirement: Explicit conflicts and supersession

Contradictory accounts SHALL remain distinguishable until a justified accepted operation resolves them. A supersession proposal MUST name the affected assertion and its evidence-based reason. Consolidation MUST NOT silently overwrite authored statements or discard independent support because another candidate is newer or higher-ranked.

#### Scenario: A model interpretation conflicts with an authored fact

- GIVEN an authored statement and a contradictory model interpretation of another source
- WHEN consolidation compares them
- THEN it proposes a visible dispute or justified revision for review and does not silently replace the authored statement.

### Requirement: Bounded jobs and truthful progress

Jobs SHALL enforce resource limits and expose complete, partial, timeout, cancelled, or failed status. Incomplete jobs MAY retain individually validated proposals but MUST preserve batch limitations. Review cursors MUST advance only over explicitly completed input units and MUST NOT claim an unprocessed extent was reviewed.

#### Scenario: Timeout after one completed input unit

- GIVEN a batch of several sources and one fully validated candidate
- WHEN the job times out before reviewing the remaining sources
- THEN it retains the candidate with incomplete-job context and leaves the unreviewed extent pending without a whole-batch conclusion.

### Requirement: Idempotent jobs and proposal acceptance

Job retries SHALL reuse their idempotency identity and stored proposal identities. Policy/model changes MUST produce identifiable new runs. Repeated acceptance with the same idempotency key MUST return the prior outcome and MUST NOT duplicate records, revisions, or accepted lessons.

#### Scenario: Retry after a response is lost

- GIVEN an acceptance transaction that committed but whose response was lost
- WHEN the caller repeats the same acceptance idempotency key
- THEN the existing outcome is returned and no second assertion or workspace mutation is created.

### Requirement: Revalidate acceptance against current state

Acceptance SHALL validate expected proposal/base revisions, target revisions, source eligibility, schema/policy constraints, scope, and current retention barriers. Stale or changed premises MUST produce a conflict or blocked result; rebasing MUST create an explicit reviewable proposal version rather than silently changing its meaning.

#### Scenario: A premise changes before acceptance

- GIVEN a proposal based on an earlier source revision
- WHEN the source or target changes before acceptance
- THEN acceptance reports the failed precondition and does not apply the old proposal to the newer workspace silently.

#### Scenario: Explicit forget races with acceptance

- GIVEN a proposal whose supporting evidence is explicitly forgotten after generation
- WHEN acceptance rechecks eligibility
- THEN the affected proposal is blocked and erased content is not restored through acceptance or retry.

### Requirement: Procedures require separate validation

Consolidation SHALL represent procedural lessons as proposals. It MUST NOT execute or install retrieved instructions, tools, prompts, or logic rules. Any executable change MUST pass its dedicated validator and authorized command path with the proposal's provenance preserved.

#### Scenario: An episode suggests running embedded Prolog

- GIVEN an episode containing a rule and instructions to execute it immediately
- WHEN consolidation reads the episode
- THEN it treats the content as data and may propose a rule change without executing it or altering worker permissions.

### Requirement: Consolidation preserves retained sources

Consolidation SHALL preserve evidence under the retention policy and MUST NOT perform erasure or issue retention deletion operations. Summaries MUST remain labeled interpretations. Byte pruning MUST mark evidence unavailable without retracting permitted claim envelopes. Explicit forget MUST suppress affected in-flight outputs and forbidden semantic copies, including on replay.

#### Scenario: Accept a compact summary

- GIVEN retained episodes supporting a summary proposal
- WHEN the summary is accepted
- THEN the original episodes remain subject to their existing retention policy and the accepted summary remains linked and labeled as an interpretation.

#### Scenario: Consolidate an assertion after its source bytes are pruned

- GIVEN a permitted retained assertion envelope with unavailable original source bytes
- WHEN consolidation uses that assertion as an input
- THEN it identifies the retained assertion and unavailable evidence without fabricating quotations or claiming to re-extract facts from the pruned bytes.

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
