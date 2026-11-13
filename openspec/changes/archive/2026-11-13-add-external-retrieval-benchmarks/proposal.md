# Add external retrieval benchmarks

## Why

The repository's evaluation suites run on authored synthetic histories, and
the optional LongMemEval adapter has only ever been declared, never executed.
There is no measurement of how Mneme's recall ranks evidence on a public
memory benchmark, or how it compares with the standard lexical baseline on the
same inputs.

LongMemEval and LMEB label the evidence turns and sessions for every question,
so retrieval quality can be scored without a reader model, a judge model, or
an online call.

## What Changes

- Add `mneme eval benchmark longmemeval` and `mneme eval benchmark lmeb`. Each
  reads a caller-supplied local copy of the dataset, commits each question's or
  scene's corpus into a scratch workspace as source revisions, queries
  production recall, and scores the ranking.
- Score with literal ports of the reference definitions: LongMemEval's
  recall-any, recall-all and NDCG (with its turn-to-session conversion and
  exclusions), and LMEB's nDCG, recall and capped recall over each scene's
  candidate documents.
- Rank the same corpora with an Okapi BM25 baseline in the same harness, once
  with the LongMemEval paper's tokenisation and once with the tokens Mneme's
  lexical index uses.
- Write a `mneme.benchmark-report` that pins the dataset revision, the digest
  of every input file, the reference harness revision, preprocessing, retriever
  configuration and data-use constraints, and keeps every query with its
  status, ranking and metrics.
- Extend the `mneme.external-benchmark-adapter` declaration with LMEB and a
  retrieval protocol that carries no reader.

## Capabilities

### New Capabilities

- `external-retrieval-benchmarks`: running public retrieval benchmarks through
  the production store and recall path, and reporting them with provenance.

### Modified Capabilities

None. The `memory-evaluation` requirement that external runs pin their
dataset, harness, preprocessing, configuration and data-use constraints is
what this change implements for retrieval runs.

## Impact

Prerequisites: `add-canonical-workspace`, `add-evidence-memory`,
`add-hybrid-recall`, `add-memory-evaluation`.

No product behaviour changes. Benchmark data is never committed or downloaded
by the repository; reports name the files a run read and their digests.
