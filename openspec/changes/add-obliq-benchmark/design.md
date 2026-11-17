# Design: add-obliq-benchmark

## Input identity and data boundary

The adapter reads a local Hugging Face repository snapshot only. `--task`
selects one of the five published task paths and `--judgements` selects exactly
one `qrels.tsv` or `qrels_pool.tsv`; the latter is available only where the
upstream repository publishes it. The immutable 40-character revision is
required, retained in the adapter declaration, and paired with size/SHA-256
records for every read file. A task-specific exclusion file is hashed exactly;
tasks without such a file bind the canonical empty map. The preprocessing
protocol itself has a SHA-256 digest.

## Candidate generation and scoring boundary

Corpus text and query text alone enter BM25 tokenization, the scratch workspace
and the native recall index. Qrels are loaded independently and only reach the
post-ranking scorer. The candidate-input digest excludes qrels and exclusions.
Per-query exclusions remove original corpus positions from the full raw ranking
before metrics and before `rankedDepth` truncation, without changing index
construction or score ordering. The original OBLIQ `_id` remains the reported
identifier.

A single run has one task, one qrels condition and one declared corpus scope.
`full` and `reduced` are explicit identity fields; the pinned current revision
checks the complete task query count in either scope and checks the published
corpus count in full scope. Reduced corpora may omit
qrel and exclusion document IDs by design, but retain the complete task query
and judgment denominator. A query limit is incomplete.

## Metrics and failures

The shared TREC metric implementation computes Recall@10/50/100 and
nDCG@10/50. Every task query receives a row. The reports retain ranking status,
reason, original ranked IDs, exact input hashes and all query rows; failures are
not omitted from denominators or mislabeled as semantic misses. Only existing
BM25 and production deterministic recall arms are enabled. This profile has no
oracle-evidence diagnostic, reader, model or external network call.
