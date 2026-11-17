# obliq-benchmark Specification

## Purpose
Measure retrieval of latent or implicit attributes on OBLIQ-Bench tasks from a caller-supplied local dataset at a pinned revision, with per-query exclusions applied before scoring, gold and pooled judgments kept as separate conditions, and failed rankings distinguished from semantic misses. Reports are retrieval measurements only; they never call a reader, judge, model or oracle.

## Requirements

### Requirement: OBLIQ run identities are separate and input-bound

The adapter SHALL run one named task and exactly one gold or pooled qrels condition from caller-supplied local inputs. Each report MUST bind its immutable dataset revision and exact corpus, query, qrels, exclusion and preprocessing digests; distinct revisions, qrels conditions and declared full/reduced scopes MUST have distinct identities.

#### Scenario: Gold and pooled labels are separate conditions

- **GIVEN** one local task with gold and pooled qrels
- **WHEN** the operator runs each condition separately
- **THEN** each report names one condition and hashes only that condition's qrels file

#### Scenario: Corpus scope is explicit

- **GIVEN** identical task inputs declared once as full and once as reduced
- **WHEN** both runs complete
- **THEN** their report identities and candidate-input digests differ by corpus scope

### Requirement: Private judgments cannot affect candidate generation

Candidate generation and index construction MUST receive corpus and query text only, never relevance labels. Per-query and task-wide exclusions SHALL remove matching original IDs from the complete candidate order before metrics and `rankedDepth` truncation; a qrel naming a task-wide exclusion SHALL be refused. Reports MUST preserve original IDs.

#### Scenario: Labels change after retrieval inputs are fixed

- **GIVEN** identical revision, corpus, query and preprocessing bytes with different private labels
- **WHEN** both candidate pipelines run
- **THEN** their candidate-input digests and rankings are identical

#### Scenario: Excluded candidates do not consume ranked depth

- **GIVEN** the first ranked document is excluded for one query
- **WHEN** its complete candidate order is scored and truncated
- **THEN** the next unexcluded document occupies the first returned position

#### Scenario: A task-wide exclusion list masks every query

- **GIVEN** WildChat's task-wide `excluded_ids.json` of scripted duplicate conversations
- **WHEN** any of its queries is ranked
- **THEN** no excluded conversation appears in its ranking, and a file whose count, task or document ids disagree with the snapshot is refused

### Requirement: Complete per-query retrieval scoring

Each selected task query MUST have a per-query result and denominator. Reports SHALL include Recall@10/50/100 and nDCG@10/50 from the shared metrics. Limits, incomplete answers and failed retrievers MUST remain explicit rather than being reported as semantic misses.

#### Scenario: One query limit is requested

- **GIVEN** a task with more queries than the requested limit
- **WHEN** the adapter writes its report
- **THEN** it retains the full dataset denominator and marks the run incomplete

#### Scenario: Malformed identities or qrels are supplied

- **GIVEN** duplicate corpus IDs or malformed, duplicate or unresolved qrels
- **WHEN** the task loader validates the local snapshot
- **THEN** it refuses the run before ranking

### Requirement: OBLIQ uses only deterministic retrieval

Only existing BM25 and native deterministic retrievers MAY run. Oracle-evidence results MUST NOT be presented as retrieval performance. External corpus content MUST remain outside the repository.

#### Scenario: Profile runs without a model or oracle

- **GIVEN** a valid local task snapshot
- **WHEN** an OBLIQ command runs
- **THEN** it uses only selected BM25/native arms and records no injected oracle evidence
