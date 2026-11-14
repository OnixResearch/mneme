# semantic-retrieval Specification

## Purpose
How an explicitly configured embedding backend adds opt-in semantic recall with bound identities, in-memory state, eligibility rechecks and attributed fallback, leaving lexical the default.

## Requirements

### Requirement: Explicit semantic retrieval

Recall SHALL keep semantic embedding retrieval opt-in and SHALL preserve lexical, structured, and character-trigram modes. A semantic request MUST identify its configured backend; unavailable, failed, timed-out, and cancelled outcomes MUST remain explicit. Fallback MUST obey caller policy and name the mode that actually supplied each result.

#### Scenario: Deterministic recall remains the default

- GIVEN a caller builds the standard lexical request without semantic configuration
- WHEN recall runs
- THEN it executes the same lexical plan as before and invokes no embedding worker.

#### Scenario: Semantic backend is unavailable

- GIVEN a caller explicitly requests semantic recall with no available worker
- WHEN the request permits fallback
- THEN lexical results may be returned only with semantic `unavailable` and lexical fallback disclosed; the response MUST NOT claim semantic execution.

### Requirement: Embedding identities and validated mapping

A semantic index MUST bind the full model, tokenizer, runtime, preprocessing, chunking, pooling, dimension, normalization, metric, worker configuration, and invocation bounds. It MUST bind each vector to exactly one input identity from the pinned eligible corpus. Missing, extra, reordered, duplicate, substituted, wrong-dimension, non-finite, and zero-vector outputs MUST be rejected before ranking.

#### Scenario: Worker rows do not match requested sources

- GIVEN the worker omits, duplicates, reorders, or substitutes an embedding output row
- WHEN semantic vectors are validated
- THEN semantic candidates are not ranked from that response and the mode reports a failed or unavailable outcome.

#### Scenario: Model or index identity changes

- GIVEN a cached semantic index under one model or preprocessing identity
- WHEN a request changes the model, tokenizer, source revision, authorization, eligibility generation, temporal filters, or semantic configuration
- THEN that cached index is not reused.

### Requirement: Bounded in-memory semantic state

Semantic exact search MUST enforce separate corpus-chunk, raw embedding-value, serialized input/output-byte, work and host-time bounds. Raw-value bounds MUST NOT derive from reader token or response-byte limits. Vectors MAY exist only in the service's context-and-model-bound in-memory cache; semantic inputs and vectors MUST NOT persist. Exceeding any exact-search bound MUST yield explicit incomplete/unavailable status, never silent truncation or completeness.

#### Scenario: Exact corpus exceeds configured bound

- GIVEN more eligible semantic chunks than the configured maximum
- WHEN semantic mode is requested
- THEN the mode reports an explicit bound outcome and does not rank a silent corpus prefix or establish absence.

#### Scenario: Semantic raw-float bound is independent of reader limits

- GIVEN a reader with distinct raw-response and generated-token limits and a separately configured semantic raw-float-value ceiling
- WHEN semantic corpus vectors are prepared
- THEN each bound is enforced independently and exceeding the semantic value ceiling is reported as an incomplete/unavailable semantic result.

### Requirement: Current eligibility during inference and release

Semantic inputs MUST come only from the request's authorized pinned index. Recall MUST recheck current scope and eligibility generation after invocation and before caching, ranking, packing, and delivery. If forgetting, replacement, or scope changes during delayed inference, the result MUST be discarded and retried or refused; semantic output MUST NOT restore erased content.

#### Scenario: Forgetting advances during embedding

- GIVEN a worker is embedding an authorized source while a forget barrier advances
- WHEN the worker returns
- THEN its vectors are discarded before cache insertion or delivery and the normal eligibility retry/barrier outcome applies.

### Requirement: Semantic ranking preserves evidence semantics

Semantic relevance MUST affect ranking only. It MUST NOT change assertion status, authorization, absence/completeness conclusions, evidence ancestry, quote provenance, or independent-support counts. Semantic candidates MUST use the existing fusion and ancestry-aware bounded context packer with stable tie-breaking and a versioned policy identity.

#### Scenario: Semantic ranking selects copied claims

- GIVEN multiple semantically similar summaries sharing one evidence root and an independently supported candidate
- WHEN semantic results are fused and packed
- THEN shared ancestry remains disclosed and copied descendants do not gain independent-support credit.

### Requirement: Controlled semantic comparison

A semantic evaluation MUST use the same authorized histories, reader, visible task/query, budgets, context policy, scoring and split as its deterministic comparison arms. Development and held-out results MUST remain separate. Fake vectors MUST be identified only as contract fixtures, and missing/unavailable semantic runs MUST NOT become scored model results or justify a default change.

#### Scenario: Semantic arm falls back

- GIVEN a semantic evaluation request whose backend is unavailable and fallback is allowed
- WHEN the run is reported
- THEN the semantic arm is marked unavailable/unscored and any lexical fallback is reported under its actual mode.
