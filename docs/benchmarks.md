# Retrieval benchmarks

Status: measured 2026-11-13 with `mneme eval benchmark`
([`add-external-retrieval-benchmarks`](../openspec/specs/external-retrieval-benchmarks/spec.md)).
These are ranking measurements on public benchmarks. They are not
question-answering accuracy and are not comparable with LongMemEval or LoCoMo QA
leaderboards.

## What is measured

Every LongMemEval question and every LMEB scene gets a fresh scratch workspace.
Its documents are committed in one commit as source revisions, and production
recall ranks them for the query text. The ranking is scored against the
benchmark's evidence labels with ports of the reference metric code. No reader,
judge or online model takes part.

| Retriever | What ranks the documents |
| --- | --- |
| `mneme-lexical` | Recall, lexical mode: share of distinct query terms a document contains, plus 0.5 for the exact phrase |
| `mneme-vector` | Recall, vector mode: cosine over hashed character trigrams (not a learned embedding) |
| `mneme-fused` | Recall, both modes combined by reciprocal-rank fusion (`rrf-k60-v1`) |
| `bm25-split-space` | Okapi BM25 ported from `rank_bm25` 0.2.2 (k1 1.5, b 0.75, epsilon 0.25) over `str.split(" ")` tokens, the LongMemEval paper's baseline |
| `bm25-alphanumeric` | The same BM25 over the lowercase alphanumeric tokens Mneme's lexical index matches |

`bm25-alphanumeric` sees exactly the tokens `mneme-lexical` sees, so the gap
between those two rows is the ranking function alone. For LMEB, "Official BM25"
is the benchmark's own `bm25.py` (bm25s with English stopwords and stemming),
run separately; it is a reference row, not part of the Mneme harness.

## Reproduce

The data is not in the repository. Take local copies at the pinned revisions:

```bash
REV=98d7416c24c778c2fee6e6f3006e7a073259d48f
curl -fLO "https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/resolve/$REV/longmemeval_s_cleaned.json"
sha256sum longmemeval_s_cleaned.json   # d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442

huggingface-cli download --repo-type dataset KaLM-Embedding/LMEB \
  --revision f9d4294be4a24b8c16d6bfb59d56a6fec4bd95c0 \
  --include 'Dialogue/*' --local-dir lmeb
```

Then run, for each granularity and each LMEB dialogue task:

```bash
mneme eval benchmark longmemeval --data longmemeval_s_cleaned.json \
  --dataset-revision "huggingface.co/datasets/xiaowu0162/longmemeval-cleaned@$REV" \
  --granularity session --ranked-depth 0 --report longmemeval-s-session.json
mneme eval benchmark lmeb --task-dir lmeb/Dialogue/LoCoMo \
  --dataset-revision huggingface.co/datasets/KaLM-Embedding/LMEB@f9d4294be4a24b8c16d6bfb59d56a6fec4bd95c0 \
  --report lmeb-LoCoMo.json
```

`--retrievers` selects a subset, `--limit` ranks only the first queries (the
report then says it is incomplete), and `--ranked-depth 0` keeps whole
rankings. Each report records the size and SHA-256 of every file it read, the
reference harness revision its protocol follows, and every query's ranking and
metrics ([report schema](evaluation-schema.md#benchmark-reports)). Two full runs
of all eight reports produced identical rankings and metrics for all 110,780
query and retriever pairs.

## LongMemEval_S

Cleaned release, 500 questions. The reference harness leaves out 30 abstention
questions and 51 questions whose evidence has no labelled user turn, so 419 are
averaged; the excluded rows remain in each report. Recall_all is the share of
questions whose evidence documents are all ranked within the cut-off; NDCG uses
the reference's own discount.

### Session level

| Retriever | Recall_all@5 | NDCG@5 | Recall_all@10 | NDCG@10 |
| --- | ---: | ---: | ---: | ---: |
| `bm25-split-space` | 0.742 | 0.772 | 0.823 | 0.794 |
| `bm25-alphanumeric` | 0.831 | 0.866 | 0.897 | 0.882 |
| `mneme-lexical` | 0.697 | 0.740 | 0.804 | 0.769 |
| `mneme-vector` | 0.621 | 0.662 | 0.749 | 0.701 |
| `mneme-fused` | 0.699 | 0.752 | 0.838 | 0.783 |

### Turn level

| Retriever | Recall_all@5 | NDCG@5 | Recall_all@10 | NDCG@10 | Recall_all@50 | NDCG@50 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `bm25-split-space` | 0.489 | 0.531 | 0.592 | 0.564 | 0.768 | 0.603 |
| `bm25-alphanumeric` | 0.613 | 0.649 | 0.721 | 0.680 | 0.862 | 0.710 |
| `mneme-lexical` | 0.470 | 0.520 | 0.563 | 0.551 | 0.776 | 0.596 |
| `mneme-vector` | 0.494 | 0.558 | 0.575 | 0.589 | 0.790 | 0.631 |
| `mneme-fused` | 0.523 | 0.575 | 0.628 | 0.609 | 0.814 | 0.647 |

### Session NDCG@10 by question type

| Question type | Questions | `bm25-split-space` | `bm25-alphanumeric` | `mneme-lexical` | `mneme-vector` | `mneme-fused` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| knowledge-update | 72 | 0.934 | 0.971 | 0.915 | 0.859 | 0.935 |
| multi-session | 121 | 0.732 | 0.829 | 0.709 | 0.672 | 0.745 |
| single-session-assistant | 5 | 0.800 | 1.000 | 0.771 | 1.000 | 0.900 |
| single-session-preference | 30 | 0.584 | 0.682 | 0.373 | 0.354 | 0.410 |
| single-session-user | 64 | 0.903 | 1.000 | 0.918 | 0.814 | 0.934 |
| temporal-reasoning | 127 | 0.768 | 0.864 | 0.761 | 0.651 | 0.742 |

## LMEB dialogue tasks

nDCG@10, the mean of the per-subset means as MTEB reports a task. Every query
is ranked over the candidate documents of its scene.

| Task | Queries | Official BM25 | `bm25-split-space` | `bm25-alphanumeric` | `mneme-lexical` | `mneme-vector` | `mneme-fused` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LoCoMo | 1976 | 0.422 | 0.264 | 0.384 | 0.278 | 0.327 | 0.331 |
| LongMemEval | 500 | 0.771 | 0.602 | 0.715 | 0.428 | 0.418 | 0.471 |
| REALTALK | 679 | 0.370 | 0.216 | 0.337 | 0.257 | 0.294 | 0.299 |
| TMD | 2134 | 0.207 | 0.146 | 0.203 | 0.173 | 0.210 | 0.210 |
| ConvoMem | 5867 | 0.559 | 0.506 | 0.559 | 0.631 | 0.598 | 0.644 |
| MemBench | 10000 | 0.589 | 0.447 | 0.544 | 0.440 | 0.542 | 0.502 |

LMEB's LongMemEval task ranks about 475 sessions per question (user turns, each
document prefixed with its date), about ten times the LongMemEval_S haystacks,
so it is harder than the LongMemEval_S runs above. Recall@10 and capped recall
are in the reports.

## Cost

Median and 95th-percentile wall time of one ranking call, and of committing a
scene's workspace and building its index (once per scene, not per query).
Release build, one thread, scratch workspaces on tmpfs, AMD Ryzen AI Max+ 395.
Medians moved by up to 1.7 times between two runs of the same reports on the
same host, so treat them as indicative.

| Run | Documents per scene | BM25 p50 ms | Mneme lexical p50 ms | Mneme fused p50 ms | Mneme fused p95 ms | Commit and index p50 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| LongMemEval_S session | 48 | 0.03 | 2.52 | 2.66 | 3.49 | 21.64 |
| LongMemEval_S turn | 244 | 0.08 | 6.41 | 7.14 | 10.90 | 40.16 |
| LMEB LoCoMo | 602 | 0.12 | 16.64 | 18.89 | 28.61 | 97.81 |
| LMEB LongMemEval | 475 | 0.47 | 22.70 | 26.37 | 42.37 | 163.15 |
| LMEB REALTALK | 873 | 0.16 | 25.24 | 28.50 | 70.47 | 144.18 |
| LMEB TMD | 634 | 0.18 | 21.55 | 25.00 | 38.72 | 104.39 |
| LMEB ConvoMem | 85 | 0.05 | 3.14 | 3.39 | 9.37 | 19.38 |
| LMEB MemBench | 93 | 0.03 | 4.76 | 5.18 | 13.42 | 32.04 |

The BM25 rows rank token lists already in memory. Each recall call loads the
pinned workspace view and packs quoted excerpts with their provenance; where
inside recall the time goes was not profiled.

## Agreement with the reference code

The reference implementations were run outside the repository with Python
3.12.15, NumPy 1.26.4, `rank_bm25` 0.2.2, `bm25s` 0.3.16, PyStemmer 3.1.0 and
`pytrec_eval` 0.5, using LongMemEval's `eval_utils.py` and `run_retrieval.py`
at `9e0b455f` and LMEB's `bm25.py` and `metric.py` at `a02ae842`.

- **Metrics.** Every per-query metric in the eight reports was recomputed from
  the report's own ranking: LongMemEval's `evaluate_retrieval` and
  `evaluate_retrieval_turn2session`, `pytrec_eval` `ndcg_cut` and `recall`, and
  LMEB's `R_cap`. Across 1,699,830 comparisons the largest difference was
  2.2e-16. Every ranked LMEB document belonged to its query's scene, and no
  ranking was empty.
- **BM25.** `bm25-split-space` reproduces the reference `flat-bm25` run on
  LongMemEval_S. The largest difference over every aggregate is 1.4e-5; the two
  rankings differ only in the order of tied scores, which NumPy's unstable sort
  breaks differently.

| Metric | Reference `flat-bm25` | `bm25-split-space` |
| --- | ---: | ---: |
| session recall_all@5 | 0.742243 | 0.742243 |
| session ndcg_any@5 | 0.771505 | 0.771505 |
| session recall_all@10 | 0.823389 | 0.823389 |
| session ndcg_any@10 | 0.793928 | 0.793928 |
| turn recall_all@10 | 0.591885 | 0.591885 |
| turn ndcg_any@10 | 0.564060 | 0.564060 |
| turn recall_all@50 | 0.768496 | 0.768496 |
| turn ndcg_any@50 | 0.603243 | 0.603248 |

## Reading the results

- **The ranking function, not tokenisation, costs Mneme the most.** On the
  same tokens, BM25 beats `mneme-lexical` by 0.11 NDCG@10 on LongMemEval_S
  sessions and on five of the six LMEB tasks. Lexical recall scores a document
  by the share of distinct query terms it contains, so "what", "did" and "my"
  count as much as "Lisbon"; it has no inverse document frequency, term
  frequency or length normalisation, and ties go to the earlier record
  (`lexical_rank` in `crates/mneme-recall/src/engine.rs`).
- **Fusion helps.** `mneme-fused` is the best Mneme configuration on
  LongMemEval_S and on five of the six LMEB tasks (vector alone is better on
  MemBench), and matches the official BM25 on TMD.
- **ConvoMem favours Mneme.** On ConvoMem (about 85 documents per scene) every
  Mneme configuration beats both BM25 variants and the official BM25.
- **LMEB's LongMemEval task and preference questions are the weak spots.**
  LMEB's LongMemEval sessions give the largest gap (0.471 fused against 0.715
  for BM25 on the same tokens and 0.771 for the official BM25), and
  single-session-preference questions score 0.373 lexical NDCG@10 against
  0.682 for BM25 on the same tokens.

## Limits

- Ranking only. Answer accuracy needs a reader and a judge, which these runs
  do not use.
- Each question or scene is a fresh workspace with a single source revision per
  document. A long-lived vault that mixes many histories, entities, claims and
  forgotten records is not what these benchmarks measure.
- LongMemEval_M (about 500 sessions per question, 2.7 GB) was not run
  directly; LMEB's LongMemEval task is of similar size per question.
- The LongMemEval paper reports retrieval on LongMemEval_M with the original
  release; these runs use the cleaned release, so the paper's tables are not a
  baseline for them.
