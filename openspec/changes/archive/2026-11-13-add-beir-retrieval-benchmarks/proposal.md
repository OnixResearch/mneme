# Add BEIR retrieval benchmarks

## Why

The existing measurements cover conversational memory and were used to select
lexical parameters. An unseen retrieval domain is needed to check transfer.
BEIR supplies independent shared-corpus retrieval tasks with explicit qrels.

## What Changes

Add `mneme eval benchmark beir --data-dir PATH --split test`, reading standard
BEIR JSONL and TSV files. Run the full corpus through production recall and
the same BM25 baselines, retain per-query results and input hashes, and report
graded relevance metrics. Run SciFact test without parameter tuning.

## Capabilities

### New Capabilities

- `beir-retrieval-benchmarks`: tooling for shared-corpus, independently labelled
  BEIR retrieval evaluations through Mneme's real recall path.

### Modified Capabilities

None. The existing benchmark report and failure accounting remain in use.

## Impact

Prerequisites: `add-external-retrieval-benchmarks`,
`add-weighted-lexical-ranking`. No dataset is committed or fetched by the
product. Input paths and dataset revision are supplied by the operator.
