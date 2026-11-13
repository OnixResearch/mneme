# beir-retrieval-benchmarks Specification

## Purpose
Measure production recall and same-input baselines on complete shared BEIR
corpora with graded relevance judgments, reproducible input-bound reports and
explicit failure or incomplete-run accounting.

## Requirements

### Requirement: Shared corpus is independent of relevance labels

The BEIR adapter SHALL rank each judged query against the complete supplied
corpus with production recall and same-input baselines. Qrels SHALL be used
only for scoring. Unknown identifiers and conflicting judgments MUST fail.

#### Scenario: A distractor is unjudged

- **GIVEN** a corpus containing a high-scoring document absent from qrels
- **WHEN** the benchmark runs
- **THEN** that document remains a candidate and may lower the ranking metric.

### Requirement: Reproducible graded retrieval evidence

Reports SHALL bind input files, dataset revision, retriever configuration and
per-query rankings to graded relevance metrics. Failed or limited runs MUST
remain incomplete; empty rankings MUST score zero rather than be omitted.

#### Scenario: Query limit is requested

- **GIVEN** more judged queries than a requested limit
- **WHEN** the adapter reports the run
- **THEN** the report states it is incomplete and still used the whole corpus.
