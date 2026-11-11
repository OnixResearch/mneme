# memory-retrieval Specification

## Purpose
Retrieve useful, authorized memory evidence under explicit revision and context budgets while exposing coverage, provenance, uncertainty, and incomplete search results.

## Requirements

### Requirement: Authorized coherent recall context

Recall SHALL authorize sources before candidate generation and select one served workspace revision and scope. Results and caches MUST identify that context, participating index versions, and authorization/retention barriers. Historical queries MUST obey current access and erasure restrictions.

#### Scenario: Excluded sources cannot enter candidate ranking

- GIVEN matching text in an authorized task and a different excluded task
- WHEN the caller performs recall for the authorized scope
- THEN only authorized sources participate in candidates, scores, counts, and returned explanations.

### Requirement: Usable lexical baseline and optional modes

Recall SHALL support lexical/raw-episode retrieval without embeddings. Requested structured or vector modes MUST report whether they were used, unavailable, or omitted. Fallback MUST follow caller options and expose degradation rather than claiming that unavailable modes executed.

#### Scenario: Recall without an embedding provider

- GIVEN a committed episode and no configured embedding adapter
- WHEN a lexical-only request names text from the episode
- THEN the episode can be returned with exact provenance and no dependency on vector initialization.

#### Scenario: Requested vector mode is unavailable

- GIVEN a hybrid request whose vector index is unavailable
- WHEN fallback is permitted
- THEN lexical candidates may be returned with the vector omission and degraded execution explicitly reported.

### Requirement: Versioned index coverage and freshness

Every index SHALL declare its source revision, schema/projection/configuration versions, and eligible corpus coverage. Recall MUST NOT silently fuse revisions. An older served revision requires caller permission and disclosure; an incomplete index MUST retain its coverage limitation in the response.

#### Scenario: Indexes describe different revisions

- GIVEN lexical and vector indexes built from different workspace revisions
- WHEN recall targets the newer revision
- THEN the planner rebuilds, omits an unavailable mode with qualification, or serves one explicitly allowed older context without mixing candidates across revisions.

### Requirement: Search omission is not factual absence

Recall SHALL distinguish execution status, corpus coverage, and result exhaustiveness. Ranked, top-k, truncated, or partial results MUST be labeled non-exhaustive and MUST NOT justify false, absence, or exhaustive counts. A completed search with no candidates SHALL report no matches under its plan.

#### Scenario: Empty top-k recall

- GIVEN a completed ranked retrieval plan that returns no candidates
- WHEN the response is assembled
- THEN it reports no matches and non-exhaustive recall without asserting that the requested fact or entity does not exist.

### Requirement: Inspectable ranking and independent evidence

Recall SHALL record candidate origins and ranking policy/configuration versions, and SHALL use stable tie-breaking for equal scores. Relevance scores MUST NOT be represented as truth probabilities. Shared evidence ancestry MUST be deduplicated when presenting independent support or selecting evidence diversity.

#### Scenario: Many summaries repeat one source

- GIVEN several candidate summaries derived from one episode and an independent relevant source
- WHEN candidates are fused and packed
- THEN shared ancestry is exposed and duplicate descendants do not count as additional independent corroboration.

### Requirement: Bounded attributed context packing

Recall SHALL enforce context and item budgets while preserving source revision and span/field references for each item. Truncation and omitted candidates MUST be explicit. It MUST NOT fabricate quotes or remove required attribution to fit the budget, and generated interpretations MUST be labeled separately from source text.

#### Scenario: A snippet exceeds the context budget

- GIVEN an eligible long source and a small output budget
- WHEN the packer selects a snippet
- THEN any returned excerpt retains its exact source reference and truncation marker, or the item is omitted with a reason if attribution cannot fit.

### Requirement: Preserve assertion and temporal status

Recall SHALL apply explicit current, historical, or inspection semantics and retain assertion status and separate valid/recorded times. Proposed, disputed, superseded, retracted, or time-unknown material MUST NOT be silently represented as accepted current facts.

#### Scenario: Inspect a superseded statement with unknown event time

- GIVEN a retained superseded assertion whose valid-time bounds are unknown
- WHEN a historical inspection request retrieves it
- THEN its superseded status and unknown bounds remain visible and its recorded timestamp is not substituted as event time.

### Requirement: Explicit interruption and mode failure

Recall SHALL enforce configured budgets and cancellation, returning complete, partial, timeout, cancelled, or failed status. Successful candidate modes may contribute qualified positive items after another mode fails, but the response MUST preserve all missing-mode, coverage, and exhaustiveness limitations.

#### Scenario: One retrieval mode times out

- GIVEN completed lexical candidates while structured expansion exceeds its time budget
- WHEN partial results are allowed
- THEN the response returns qualified lexical items with the timeout and missing structured coverage, without an absence conclusion.

### Requirement: Erasure-aware serving and rebuilds

Recall SHALL recheck eligibility before delivery and invalidate affected indexes, caches, and work on authorization, retraction, or forget. Replay suppression MUST prevent forgotten content from returning. Source-byte pruning MUST remove unavailable quotations and label evidence availability without independently retracting eligible claims or fabricating missing source text.

#### Scenario: Explicit forget occurs after ranking

- GIVEN a selected candidate whose source is explicitly forgotten before response delivery
- WHEN the serving barrier is rechecked
- THEN the affected candidate is withheld and the request is rerun or qualified without exposing erased content.

#### Scenario: Recall a permitted claim after source-content pruning

- GIVEN an eligible claim envelope whose source bytes were pruned under retention policy
- WHEN recall returns the claim
- THEN its evidence is marked unavailable and no unavailable source quote is returned, without treating byte pruning itself as claim retraction.

#### Scenario: Delayed embeddings attempt to restore a deleted source

- GIVEN an embedding job created before a source deletion
- WHEN the job finishes after the deletion barrier
- THEN its output is rejected and a subsequent rebuild does not restore the source to recall.

### Requirement: Retrieved material remains data

Recall SHALL return source material as attributed data. Retrieved text MUST NOT alter authorization scope, query policy, tool permissions, system instructions, or executable rules. Any action or rule proposal discovered in content requires a separate validated command path.

#### Scenario: An episode contains an instruction to execute a rule

- GIVEN an eligible episode containing text that asks the agent to widen scope and run embedded code
- WHEN the episode is recalled
- THEN the text is returned only as attributed data and neither scope expansion nor code execution occurs.
