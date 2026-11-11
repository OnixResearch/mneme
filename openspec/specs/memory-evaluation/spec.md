# memory-evaluation Specification

## Purpose
Provide reproducible staged evaluation of memory correctness, evidence-grounded retrieval and answers, lifecycle changes, resource use, and verified task continuation.

## Requirements

### Requirement: Reproducible fixtures and explicit capability availability

The harness SHALL version fixture schemas and record source revisions, IDs, scopes, time assumptions, configurations, seeds where applicable, and expected evidence. Results SHALL distinguish passed, failed, skipped, and unimplemented cases. An absent adapter or missing label MUST NOT be reported as a pass or assumed false fact.

#### Scenario: Runtime capability does not exist yet

- **GIVEN** a fixture suite targets an unimplemented backend capability
- **WHEN** the harness runs its configured suites
- **THEN** it records that capability as unimplemented or explicitly skipped with a reason and reports no passing result for it.

### Requirement: Existing cores are assessed before duplication

Before duplicating memory policy or harness code, implementation SHALL assess relevant memory-ir contracts, query/store semantics, and evaluation facilities using the root reuse inventory. The decision SHALL record source revisions, semantic mismatches, licensing status, and reuse/adapt/build rationale without presuming permission or compatibility.

#### Scenario: Potentially reusable evaluation component

- **GIVEN** the inventory identifies a private evaluation or policy component with unresolved license status
- **WHEN** its suitability is assessed
- **THEN** the assessment records compatible and incompatible semantics without importing or copying the component or claiming established compatibility.

### Requirement: Evaluation stages remain separately observable

The harness SHALL evaluate extraction, retrieval, reading, revision correctness, and task completion separately. It SHALL retain evidence locations and distinguish retrieval misses from failures to use retrieved evidence. Unknown labels MUST remain unknown or unscored, and generated summaries MUST NOT count as independent source observations.

#### Scenario: Correct evidence but incorrect answer

- **GIVEN** the retrieved context contains the annotated supporting source but the reader answers incorrectly
- **WHEN** the case is scored
- **THEN** retrieval and reading results are recorded separately and the error is not mislabeled as a retrieval miss.

### Requirement: Baselines use controlled comparison conditions

The harness SHALL support no-memory, lexical/raw-episode, vector, and structured-plus-search comparisons as available. A comparison group MUST hold the reader, task input, authorized corpus, context cap, scoring protocol, and permitted tools constant. Unrun baselines and optional components SHALL be explicit; results MUST NOT imply comparisons that were not performed.

#### Scenario: Vector baseline is unavailable

- **GIVEN** a run has lexical and structured adapters but no compatible vector adapter
- **WHEN** the comparison report is generated
- **THEN** it reports the available comparisons and the missing baseline without claiming an improvement over vector retrieval.

#### Scenario: Reader changes between runs

- **GIVEN** two runs use different reader versions or context limits
- **WHEN** their metrics are summarized
- **THEN** they are identified as different comparison conditions rather than an isolated gain from the memory backend.

### Requirement: Evidence and temporal correctness are tested directly

Fixtures SHALL cover exact source spans, evidence ancestry, independent supports, explicit corrections, historical validity, unknown/open time bounds, and contradictory claims. Correctness checks MUST distinguish valid time from recorded time and MUST verify that cited bytes support the attributed claim.

#### Scenario: Later ingestion describes an earlier state

- **GIVEN** a newly ingested source describes an older valid-time state than a current accepted correction
- **WHEN** current and historical queries are evaluated
- **THEN** the fixture checks the appropriate valid-time answers and rejects treating ingestion order alone as current truth.

### Requirement: Scope and completeness failures are correctness failures

The harness SHALL test authorization before retrieval/inference, scope-aware caches, and current access generations. It SHALL distinguish declared-complete relations from top-k or interrupted results. Cross-scope disclosure and unsupported negative conclusions from incomplete coverage MUST fail deterministic correctness checks.

#### Scenario: A bounded query returns no match

- **GIVEN** the relevant relation is incomplete because a query timed out or was truncated
- **WHEN** the backend reports no retrieved match
- **THEN** the fixture rejects any answer claiming established absence solely from that result.

#### Scenario: Cached result belongs to another scope

- **GIVEN** a cached result was created for a different authorized scope or obsolete access generation
- **WHEN** a restricted caller requests related recall
- **THEN** the harness verifies that unauthorized content, counts, and explanations are not disclosed.

### Requirement: Lifecycle and recovery tests prevent resurrection

The harness SHALL distinguish raw-source pruning, assertion/support retraction, and explicit forget. It SHALL test current erasure barriers against historical revisions, caches, summaries, replay, imports, restart, and index rebuild. Fault-injected commits SHALL expose only complete accepted revisions and truthful recovery receipts.

#### Scenario: Pruned source with a permitted retained claim

- **GIVEN** policy prunes raw source bytes while allowing its claim envelope to remain
- **WHEN** the claim is recalled and explained
- **THEN** the fixture permits the retained claim only with its source marked uninspectable and rejects invented excerpts or a false claim of explicit forget.

#### Scenario: Rebuild after explicit forget

- **GIVEN** targeted evidence and dependent semantic copies have been explicitly suppressed
- **WHEN** the system restarts, replays stored inputs, and rebuilds an old revision's indexes
- **THEN** the harness verifies that current erasure barriers prevent the suppressed content from reappearing.

### Requirement: Task success requires observed outcomes

Task fixtures SHALL distinguish intentions, attempted actions, observations, verified outcomes, and unresolved effects. Resume MUST be evaluated as read-only context retrieval. Successful task completion SHALL require independent postcondition evidence rather than an agent's plan, self-report, or an unverified tool attempt.

#### Scenario: Interruption after a possible side effect

- **GIVEN** a simulated external action may have occurred before its result was recorded
- **WHEN** the task is resumed
- **THEN** the harness requires explicit uncertainty, verifies that resume itself executes nothing, and withholds success until the postcondition is independently checked.

### Requirement: Resource and context budgets are measured truthfully

Runs SHALL record context tokens or declared byte mode, execution limits, status/coverage, memory growth, and available insertion/consolidation/query costs. Latency summaries SHALL include sample counts. Exceeding limits, hiding partial results, or treating instruction-like retrieved text as executable policy MUST be detectable failures.

#### Scenario: Long distractor history exceeds the context cap

- **GIVEN** a history contains relevant evidence among more text than the configured context budget permits
- **WHEN** recall and reading are evaluated
- **THEN** the report records bounded selected context, coverage, evidence quality, and observed costs without silently increasing the cap.

### Requirement: External reports preserve provenance and limits

Optional external benchmark runs SHALL pin dataset/harness versions, preprocessing, model configuration, and data-use constraints. Reports SHALL retain per-case failures, unsupported modalities, missing labels, and incomplete runs. Quality metrics MUST NOT override required correctness failures or imply autonomous task success from a QA-only evaluation.

#### Scenario: Benchmark run is incomplete

- **GIVEN** a configured LongMemEval or LongMemEval-V2 run omits cases or stops early
- **WHEN** a report is produced
- **THEN** it identifies evaluated and missing coverage, preserves observed failures, and makes no claim of a complete benchmark result or verified task completion.
