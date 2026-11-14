# hidden-answer-evaluation Specification

## Purpose
How reader and extractor models are evaluated without seeing expected answers, using visible-only inputs, private post-invocation scoring and controlled memory conditions.

## Requirements

### Requirement: Model inputs exclude private scoring information

Reader and extractor invocations SHALL consume explicit visible-input types. Private gold labels, expected answers/spans, future observations and unauthorized source content MUST NOT appear in requests. Changing only private expected values SHALL leave adapter input identities unchanged.

#### Scenario: Private answer changes

- **WHEN** an evaluator changes only a gold label without changing visible sources or questions
- **THEN** the serialized adapter request and its digest SHALL remain identical
- **AND** evaluator scoring MAY change

### Requirement: Executed reader and extractor outcomes remain distinct

Known-pattern contracts, authored ingestion, scripted worker controls and actual model experiments SHALL have distinguishable identities. Extractors SHALL emit proposals from visible sources rather than gold labels. Valid citations SHALL NOT self-accept a proposal or certify semantic support.

#### Scenario: An observed answer has a fabricated citation

- **WHEN** a reader returns the expected answer but cites bytes or a source outside its supplied context
- **THEN** citation validation SHALL fail independently of answer text

### Requirement: Controlled memory comparison uses observed arms

Experiments SHALL execute no-memory and supported recall conditions using matching reader, corpus, task, scoring, split and budget identities. They SHALL retain raw invocation identities, measured time, available usage, text-budget use and serialized reader-input size. Unavailable or incomplete arms and unscored questions MUST NOT count as passes or improvements.

#### Scenario: Missing semantic worker

- **WHEN** no semantic worker is configured
- **THEN** deterministic conditions MAY run
- **AND** the semantic condition SHALL remain explicitly missing or unavailable

#### Scenario: Oracle-evidence replay

- **WHEN** an oracle replay supplies eligible source extents to diagnose a retrieval miss
- **THEN** it SHALL use the same question/context reader interface without adding an expected-answer field
- **AND** its result SHALL remain separate from actual-recall outcomes
