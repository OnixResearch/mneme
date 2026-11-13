# external-retrieval-benchmarks Specification

## Purpose
Retrieval-only runs of public memory benchmarks (LongMemEval, LMEB) through the
production store and recall path, scored with ports of the reference metrics
next to a same-harness BM25 baseline, and reported with pinned inputs and every
query kept.

## Requirements

### Requirement: Benchmark corpora are served by the production path

A benchmark run SHALL commit each question's or scene's corpus into a fresh
scratch workspace through the store's commit command, one source revision per
corpus document, and SHALL rank it with production recall. The harness SHALL
NOT give Mneme a benchmark-specific index, ranking or answer.

#### Scenario: A LongMemEval question is ranked

- **GIVEN** a LongMemEval question whose haystack holds 48 sessions
- **WHEN** the run ranks it at session granularity
- **THEN** a scratch workspace receives 48 source revisions in one commit
- **AND** the Mneme ranking is the order of the source candidates that recall returned for the question text

### Requirement: Runs pin their inputs and protocol

A benchmark report SHALL record the dataset revision, the path, size and
SHA-256 digest of every input file read, the reference harness revision the
protocol follows, the preprocessing, the configuration of every retriever, and
the data-use constraints. The repository SHALL NOT commit or download
benchmark data.

#### Scenario: A report is reproduced

- **GIVEN** two runs over the same input files with the same binary and arguments
- **WHEN** both reports are compared
- **THEN** they name identical input digests and protocol pins
- **AND** every ranking and metric is identical

### Requirement: Metrics follow the reference definitions

LongMemEval runs SHALL score recall-any, recall-all and NDCG at 1, 3, 5, 10, 30
and 50 as the reference harness defines them, including its turn-to-session
conversion for turn granularity, and SHALL leave abstention questions and
questions without a labelled user turn out of the averages. LMEB runs SHALL
score nDCG, recall and capped recall at 1, 5, 10, 25 and 50 against the
graded relevance labels, over the candidate documents of the query's scene.

#### Scenario: A turn-level ranking is converted to sessions

- **GIVEN** a turn-level ranking whose top ten turns come from four sessions
- **WHEN** session metrics at 5 are computed
- **THEN** the cut-off grows until five distinct sessions are covered, as in the reference harness

#### Scenario: An abstention question is ranked

- **GIVEN** a question whose identifier ends in `_abs`
- **WHEN** the averages are computed
- **THEN** the question keeps its per-query row and is counted as excluded, not averaged

### Requirement: A same-harness baseline sees identical inputs

Every run SHALL rank the same documents for the same queries with an Okapi
BM25 baseline using the reference parameters (k1 1.5, b 0.75, epsilon 0.25),
once over the space-split tokens of the LongMemEval paper and once over the
terms Mneme's lexical index uses, as `mneme_recall::lexical_terms` produces
them.

#### Scenario: Baseline and Mneme are compared

- **WHEN** a report lists Mneme and BM25 scores for a query
- **THEN** both rankings come from the same corpus documents, query text and candidate set

#### Scenario: Mneme's terms change

- **GIVEN** Mneme's lexical terms became stems
- **WHEN** a run ranks a query with the same-term baseline
- **THEN** the baseline reads the stems from the function recall indexes with, so the two still see the same terms

### Requirement: Failures and partial runs stay visible

Every query SHALL appear in the report with a status for every retriever. A
recall answer that is not complete, or a query that cannot be ranked, SHALL be
reported with its reason and SHALL count against the averages rather than be
dropped. A run limited to part of the dataset SHALL be marked incomplete.

#### Scenario: Recall stops early

- **GIVEN** recall returns a partial answer for one query
- **WHEN** the report is written
- **THEN** that query carries status `incomplete` with the reason
- **AND** the run's summary counts it and averages the ranking it did return

#### Scenario: A run is limited

- **WHEN** a run is started with `--limit 10`
- **THEN** the report covers ten queries and states that the run is incomplete

### Requirement: Retrieval declarations carry no reader

The `mneme.external-benchmark-adapter` declaration SHALL accept LMEB and a
`retrieval` protocol. A retrieval declaration SHALL NOT name a reader; an
answer declaration SHALL name one.

#### Scenario: A retrieval run is declared

- **WHEN** a retrieval-protocol declaration names a reader
- **THEN** validation refuses it
