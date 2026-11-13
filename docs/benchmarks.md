# Retrieval benchmarks

Status: measured 2026-11-13 with `mneme eval benchmark`
([`external-retrieval-benchmarks`](../openspec/specs/external-retrieval-benchmarks/spec.md)).
The tables are for lexical index `mneme-lexical-bm25-v2`, which weights English
stems by rarity ([`lexical-relevance`](../openspec/specs/lexical-relevance/spec.md)).
The [first runs](#first-runs-unweighted-lexical-ranking), with the unweighted
`mneme-lexical-token-v1` score, are kept for comparison. These are ranking
measurements on public benchmarks. They are not question-answering accuracy and
are not comparable with LongMemEval or LoCoMo QA leaderboards.

The first LongMemEval and LMEB tables retain the equal-weight `rrf-k60-v1`
fusion measurements. Current weighted-fusion results and the independent
SciFact transfer check are in [Weighted auxiliary fusion](#weighted-auxiliary-fusion).

## What is measured

Every LongMemEval question and every LMEB scene gets a fresh scratch workspace.
Its documents are committed in one commit as source revisions, and production
recall ranks them for the query text. The ranking is scored against the
benchmark's evidence labels with ports of the reference metric code. No reader,
judge or online model takes part.

| Retriever | What ranks the documents |
| --- | --- |
| `mneme-lexical` | Recall, lexical mode: BM25 (k1 1.2, b 0.25) over English stems, statistics from the scene's own index, plus 1 for the exact phrase |
| `mneme-vector` | Recall, vector mode: cosine over hashed character trigrams (not a learned embedding) |
| `mneme-fused` | Recall, both modes combined by reciprocal-rank fusion (`rrf-k60-v1`) |
| `bm25-split-space` | Okapi BM25 ported from `rank_bm25` 0.2.2 (k1 1.5, b 0.75, epsilon 0.25) over `str.split(" ")` tokens, the LongMemEval paper's baseline |
| `bm25-mneme-terms` | The same BM25 over Mneme's lexical terms, read from `mneme_recall::lexical_terms` |

`bm25-mneme-terms` sees exactly the terms `mneme-lexical` sees, so the gap
between those two rows is the scoring alone. For LMEB, "Official BM25" is the
benchmark's own `bm25.py` (bm25s with English stopwords and stemming), run
separately; it is a reference row, not part of the Mneme harness.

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
metrics ([report schema](evaluation-schema.md#benchmark-reports)). Runs are
deterministic: two full runs of the first binary agreed on all 110,780 query
and retriever pairs, three runs of the current binary agreed on every lexical
ranking of 150 questions of two tasks, and the rankings of the retrievers the ranking
change did not touch (`bm25-split-space`, `mneme-vector`) are identical across
the two binaries for all 22,156 queries.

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
| `bm25-mneme-terms` | 0.854 | 0.884 | 0.931 | 0.900 |
| `mneme-lexical` | 0.852 | 0.874 | 0.924 | 0.890 |
| `mneme-vector` | 0.621 | 0.662 | 0.749 | 0.701 |
| `mneme-fused` | 0.742 | 0.791 | 0.909 | 0.827 |

### Turn level

| Retriever | Recall_all@5 | NDCG@5 | Recall_all@10 | NDCG@10 | Recall_all@50 | NDCG@50 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `bm25-split-space` | 0.489 | 0.531 | 0.592 | 0.564 | 0.768 | 0.603 |
| `bm25-mneme-terms` | 0.661 | 0.693 | 0.754 | 0.719 | 0.909 | 0.748 |
| `mneme-lexical` | 0.671 | 0.694 | 0.745 | 0.717 | 0.902 | 0.745 |
| `mneme-vector` | 0.494 | 0.558 | 0.575 | 0.589 | 0.790 | 0.631 |
| `mneme-fused` | 0.582 | 0.635 | 0.687 | 0.666 | 0.876 | 0.701 |

### Session NDCG@10 by question type

| Question type | Questions | `bm25-split-space` | `bm25-mneme-terms` | `mneme-lexical` | `mneme-vector` | `mneme-fused` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| knowledge-update | 72 | 0.934 | 0.974 | 0.971 | 0.859 | 0.946 |
| multi-session | 121 | 0.732 | 0.877 | 0.871 | 0.672 | 0.803 |
| single-session-assistant | 5 | 0.800 | 1.000 | 1.000 | 1.000 | 1.000 |
| single-session-preference | 30 | 0.584 | 0.704 | 0.642 | 0.354 | 0.528 |
| single-session-user | 64 | 0.903 | 0.994 | 0.994 | 0.814 | 0.949 |
| temporal-reasoning | 127 | 0.768 | 0.874 | 0.863 | 0.651 | 0.785 |

## LMEB dialogue tasks

nDCG@10, the mean of the per-subset means as MTEB reports a task. Every query
is ranked over the candidate documents of its scene.

| Task | Queries | Official BM25 | `bm25-split-space` | `bm25-mneme-terms` | `mneme-lexical` | `mneme-vector` | `mneme-fused` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LoCoMo | 1976 | 0.422 | 0.264 | 0.419 | 0.417 | 0.327 | 0.387 |
| LongMemEval | 500 | 0.771 | 0.602 | 0.723 | 0.728 | 0.418 | 0.574 |
| REALTALK | 679 | 0.370 | 0.216 | 0.371 | 0.355 | 0.294 | 0.342 |
| TMD | 2134 | 0.207 | 0.146 | 0.204 | 0.179 | 0.210 | 0.203 |
| ConvoMem | 5867 | 0.559 | 0.506 | 0.580 | 0.634 | 0.598 | 0.643 |
| MemBench | 10000 | 0.589 | 0.447 | 0.620 | 0.578 | 0.542 | 0.581 |

LMEB's LongMemEval task ranks about 475 sessions per question (user turns, each
document prefixed with its date), about ten times the LongMemEval_S haystacks,
so it is harder than the LongMemEval_S runs above. Recall@10 and capped recall
are in the reports.

For scale, the [LMEB paper](https://arxiv.org/abs/2603.12572) (Table 16,
without instructions) reports 15 embedding models whose median nDCG@10 is 0.408
on LoCoMo, 0.696 on LongMemEval, 0.383 on REALTALK, 0.211 on TMD, 0.584 on
ConvoMem and 0.696 on MemBench. Those runs were not repeated here.

## Change from the unweighted ranking

Paired difference in NDCG@10 between the current and the first runs, per query
on identical inputs, with a 95% bootstrap interval (2,000 resamples, stratified
by subset for LMEB).

| Run | `mneme-lexical` | `mneme-fused` | `mneme-lexical` − `bm25-mneme-terms` | `mneme-fused` − `mneme-lexical` |
| --- | --- | --- | --- | --- |
| LongMemEval_S sessions | +0.121 [+0.101, +0.142] | +0.044 [+0.030, +0.058] | −0.010 [−0.018, −0.003] | −0.063 [−0.079, −0.046] |
| LongMemEval_S turns | +0.166 [+0.144, +0.189] | +0.057 [+0.043, +0.073] | −0.002 [−0.013, +0.008] | −0.051 [−0.069, −0.034] |
| LMEB LoCoMo | +0.139 [+0.125, +0.154] | +0.057 [+0.047, +0.066] | −0.003 [−0.011, +0.007] | −0.030 [−0.040, −0.020] |
| LMEB LongMemEval | +0.301 [+0.264, +0.336] | +0.103 [+0.078, +0.129] | +0.006 [−0.013, +0.024] | −0.154 [−0.183, −0.127] |
| LMEB REALTALK | +0.098 [+0.078, +0.119] | +0.043 [+0.031, +0.057] | −0.016 [−0.030, −0.002] | −0.013 [−0.028, +0.001] |
| LMEB TMD | +0.007 [−0.001, +0.014] | −0.008 [−0.016, +0.000] | −0.025 [−0.033, −0.016] | +0.023 [+0.015, +0.032] |
| LMEB ConvoMem | +0.003 [−0.003, +0.008] | −0.001 [−0.005, +0.003] | +0.054 [+0.049, +0.059] | +0.009 [+0.005, +0.013] |
| LMEB MemBench | +0.139 [+0.134, +0.143] | +0.078 [+0.075, +0.082] | −0.042 [−0.045, −0.039] | +0.003 [−0.000, +0.006] |

The weights were chosen on a Python replica of the score that reproduced all
21,575 per-query results of the first runs (see the
[design](../openspec/changes/archive/2026-11-13-add-weighted-lexical-ranking/design.md)).
It predicted every current `mneme-lexical` NDCG@10 to within 0.0005. b was chosen
on these same benchmarks; there is no held-out set.

## Cost

Median and 95th-percentile wall time of one ranking call, and of committing a
scene's workspace and building its index (once per scene, not per query).
Release build, one thread, scratch workspaces on tmpfs, AMD Ryzen AI Max+ 395.
These figures are from the first runs, on a quieter host; medians moved by up
to 1.7 times between two runs of the same reports, so treat them as indicative.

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

The weighted ranking was timed against the first binary in an interleaved A/B:
three rounds of each binary, lexical mode, the first 150 questions of
LongMemEval_S turns and of LMEB LongMemEval, with a host load average near 20.
The medians overlapped in every pairing: per query 10.3–13.6 ms against
11.4–16.4 ms on turns and 44.8–61.7 ms against 48.5–65.8 ms on LMEB
LongMemEval; commit and index 55–71 ms against 57–79 ms and 307–392 ms against
284–367 ms. No cost of stemming or weighting was measurable at that noise
level.

The BM25 rows rank token lists already in memory. Each recall call loads the
pinned workspace view and packs quoted excerpts with their provenance; where
inside recall the time goes was not profiled.

## Agreement with the reference code

The reference implementations were run outside the repository with Python
3.12.15, NumPy 1.26.4, `rank_bm25` 0.2.2, `bm25s` 0.3.16, PyStemmer 3.1.0 and
`pytrec_eval` 0.5, using LongMemEval's `eval_utils.py` and `run_retrieval.py`
at `9e0b455f` and LMEB's `bm25.py` and `metric.py` at `a02ae842`.

- **Metrics.** Every per-query metric in the eight current reports was
  recomputed from the report's own ranking: LongMemEval's `evaluate_retrieval`
  and `evaluate_retrieval_turn2session`, `pytrec_eval` `ndcg_cut` and
  `recall`, and LMEB's `R_cap`. Across 1,699,830 comparisons the largest
  difference was 1.1e-16 (2.2e-16 for the first runs). Every ranked LMEB
  document belonged to its query's scene, and no ranking was empty.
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

- **Lexical recall now ranks with BM25.** Over the same terms, `mneme-lexical`
  is statistically tied with `bm25-mneme-terms` on LongMemEval_S turns, LoCoMo
  and LMEB's LongMemEval, ahead on ConvoMem (+0.054), and behind by 0.010 to
  0.042 on the other four runs. It is above the official LMEB BM25 on ConvoMem
  and within 0.043 of it on the other five tasks.
- **Rarity weighting did most of the work.** In the replica it recovered most
  of the gap before stemming was added. The largest gains were +0.301 on LMEB's
  LongMemEval sessions and +0.166 on LongMemEval_S turns. Preference questions
  rose from 0.373 to 0.642, still the weakest LongMemEval type.
- **TMD and ConvoMem did not move.** TMD asks about time ("what did we discuss
  167 days ago?"), which no word weighting answers. On ConvoMem the evidence
  turns are longer than the others, which the old score happened to favour;
  the mild length normalisation (b 0.25) kept that advantage.
- **Fusion now costs ranking quality.** With lexical stronger, adding the
  trigram vector through reciprocal-rank fusion lowers NDCG@10 on four runs (by
  up to 0.154), raises it on TMD and ConvoMem, and makes no significant
  difference on REALTALK and MemBench. Every product default
  (the agent API, consolidation and the desktop recall panel) uses lexical mode
  alone; fused mode is opt-in.

## Weighted auxiliary fusion

Policy `weighted-rrf-k60-lex4-vector1-v2` keeps k=60 and weights lexical and
structured rankings by 1. Character-trigram ranking receives weight 0.25 when
a nonempty lexical ranking participates, otherwise 1. The quarter weight and
acceptance rule were fixed before inspecting SciFact test results. Product
defaults remain lexical-only; no learned embedding or vision model was added.

NDCG@10 through production recall:

| Run | Scored queries | Equal RRF | Weighted RRF | Lexical only |
| --- | ---: | ---: | ---: | ---: |
| LongMemEval_S sessions | 419 | 0.8270 | 0.8735 | 0.8898 |
| LongMemEval_S turns | 419 | 0.6659 | 0.7036 | 0.7170 |
| BEIR SciFact test | 300 | 0.5815 | 0.6391 | 0.6786 |

The two LongMemEval runs reproduce the frozen development replay and keep
lexical/vector rankings unchanged. Their per-query metrics agree with the
reference implementation within 1.1e-16. They are not held-out comparisons.

SciFact ranks every query against all 5,183 abstracts, with title and text
concatenated. All 22,500 per-query metric comparisons against `pytrec_eval`
and capped-recall arithmetic agree exactly. An independent rank replay
reproduces all 300 production weighted rankings, then evaluates equal RRF
and a deterministic shuffled-vector control on the same candidates.

| SciFact paired contrast | Mean NDCG@10 difference | Bootstrap 95% interval |
| --- | ---: | --- |
| Weighted − equal RRF | +0.0576 | [+0.0376, +0.0781] |
| Weighted − lexical | −0.0395 | [−0.0638, −0.0159] |
| Weighted − shuffled-vector fusion | +0.0365 | [+0.0066, +0.0640] |

These use 2,000 paired resamples, seed 20261113. The frozen acceptance rule
was a nonnegative mean change from equal RRF and an interval lower bound no
worse than −0.01: **passed**. Lexical-only still wins. The six LMEB tasks were
not rerun for this fusion change; their earlier equal-RRF rows remain labelled
above. NFCorpus remains untouched, not another tuning set.

For SciFact, `bm25-split-space` scores 0.5162 NDCG@10, `bm25-mneme-terms`
0.6786, and character-trigram-only 0.4560. This evaluates text evidence
ranking, not claim verification or image understanding.

```bash
mneme eval benchmark beir --data-dir beir/scifact --split test \
  --dataset-revision beir/scifact-536e14446a0ba56ed1398ab1055f39fe852686ecad24a6306c80c490fa8e0165 \
  --ranked-depth 0 --report scifact.json
```

The report binds `corpus.jsonl` to SHA-256
`dec31c8182f3d744c7d2c09423756fd1d17cbef75808db13ba01cc0aab4d1ac6`,
`queries.jsonl` to `8ff84a7c903f722981cd8d595c022660140c51867b27608a6d4910db86080313`,
and `qrels/test.tsv` to `0864bb985e0ca2367ba217977e72004d549054b2b06666ed9d4825ac7c21284c`.
The external reference checker creates a fresh `pytrec_eval` 0.5 evaluator per
ranking: reusing one with comma-separated cutoffs dropped all but the first
cutoff after its first call. Missing metric keys fail rather than count as zero.

## Additional benchmark selection (2026-11-13)

The following are new evaluation targets, not scores for unexecuted systems.

| Benchmark | Task and available data | Decision |
| --- | --- | --- |
| [BEIR SciFact](https://github.com/beir-cellar/beir/wiki/Datasets-available) | 300 judged claims, 5,183 scientific abstracts; nDCG@10 and recall. BEIR's test is the original SciFact development split, not its hidden test. | New unseen-domain ranking check through the BEIR adapter; full corpus, no test-set parameter tuning. |
| [MemLens](https://arxiv.org/abs/2605.14906) / [release](https://huggingface.co/datasets/xiyuRenBill/MEMLENS/tree/afa101a1907cc37db40b50d649547964387b96b7) | 789 multimodal-memory questions at four context lengths; per-turn images and captions. Answer scoring requires a vision reader and judge. | Best next memory-specific image benchmark. Attachment rendering alone cannot answer it. |
| [M-BEIR](https://huggingface.co/datasets/TIGER-Lab/M-BEIR/tree/023f7cc5425e15e3c93f6146f7295c28eae767dc) | Eight multimodal tasks, about 190K queries and a 5.6M global pool; released images occupy about 169 GB. | Useful later for a real image retrieval mode; too broad to treat caption search as equivalent. Source-dataset licenses remain applicable despite the aggregate card's license. |
| [ViDoRe V3](https://arxiv.org/abs/2601.08620) | Visual-document pages with images, extracted Markdown, graded qrels and multilingual queries. | Separate pixel retrieval from text retrieval over extracted Markdown; the latter is an explicitly derived-text baseline. |
| [Flickr30k](https://shannon.cs.illinois.edu/DenotationGraph/) 1K test | 1,000 images, five captions each; text-to-image and image-to-text Recall@1/5/10. Non-commercial research terms and underlying image rights apply. | A held-out-caption proxy can exercise caption search, but is not comparable with CLIP image retrieval. No images downloaded for this change. |
| [Mem-Gallery](https://arxiv.org/abs/2601.03515) | Multimodal conversation scenarios with 1,490 images; model/judge-driven evaluation. | Research candidate, not executable baseline image support. No result claimed. |

SciFact's [authoritative license](https://github.com/allenai/scifact/blob/master/LICENSE.md)
assigns CC BY 4.0 to claims and annotations and ODC-By 1.0 to abstracts. Older
mirrors quote conflicting/non-commercial terms; the data stays outside this
repository and is not redistributed. The official BEIR archive has MD5
`5f7d1de60b170fc8027bb7898e2efca1` and locally verified SHA-256
`536e14446a0ba56ed1398ab1055f39fe852686ecad24a6306c80c490fa8e0165`.

See [primary research](references.md#retrieval-fusion-and-images-reviewed-2026-11-13)
for the rank-fusion and image-model evidence guiding these choices.

## Measurement limits

- Ranking only. Answer accuracy needs a reader and a judge, which these runs
  do not use.
- Each question or scene is a fresh workspace with a single source revision per
  document. A long-lived vault that mixes many histories, entities, claims and
  forgotten records is not what these benchmarks measure.
- The stemmer is English; text in other languages is stemmed by English rules.
- LongMemEval_M (about 500 sessions per question, 2.7 GB) was not run
  directly; LMEB's LongMemEval task is of similar size per question.
- The LongMemEval paper reports retrieval on LongMemEval_M with the original
  release; these runs use the cleaned release, so the paper's tables are not a
  baseline for them.

## First runs: unweighted lexical ranking

NDCG@10 with `mneme-lexical-token-v1`, which scored a document by the share of
distinct query words it contains plus 0.5 for the exact phrase, over unstemmed
lowercase words. `bm25-alphanumeric` was BM25 over those unstemmed words. The
`bm25-split-space` and `mneme-vector` results are identical to the current
tables.

| Run | `bm25-alphanumeric` | `mneme-lexical` | `mneme-fused` |
| --- | ---: | ---: | ---: |
| LongMemEval_S sessions | 0.882 | 0.769 | 0.783 |
| LongMemEval_S turns | 0.680 | 0.551 | 0.609 |
| LMEB LoCoMo | 0.384 | 0.278 | 0.331 |
| LMEB LongMemEval | 0.715 | 0.428 | 0.471 |
| LMEB REALTALK | 0.337 | 0.257 | 0.299 |
| LMEB TMD | 0.203 | 0.173 | 0.210 |
| LMEB ConvoMem | 0.559 | 0.631 | 0.644 |
| LMEB MemBench | 0.544 | 0.440 | 0.502 |
