# Design: weighted lexical ranking

## Context

`lexical_rank` in `crates/mneme-recall/src/engine.rs` scores a document as the
share of distinct query terms it contains, plus 0.5 when the document contains
the whole query. Terms are lowercase alphanumeric runs held as a set per
document. On the retrieval benchmarks this ranked evidence below BM25 over the
same terms on LongMemEval_S and five of six LMEB dialogue tasks.

A Python replica of the score reproduced all 21,575 recorded per-query results
of those runs. Adding BM25's parts one at a time on the same documents showed
that weighting by rarity recovers most of the gap and that stemming adds
0.01 to 0.05. Length normalisation helps long sessions and hurts ConvoMem,
where the evidence turns are longer than the others.

## Decisions

### Terms are stems with counts

`lexical_terms` lowercases the text, splits it into alphanumeric runs (the
current rule) and replaces each run with its English Snowball stem from
`rust-stemmers` 1.2.0. Documents keep each stem's count and their total term
count. Queries use the same function and then their distinct stems. No stop
words are removed: in the prototype removal changed no task consistently, and
rarity weighting already gives frequent words little weight without a
language-specific list. Excerpt placement still searches for the surface query
words, so quotes are unchanged.

### Statistics live with the index they describe

`CachedIndex::new` computes the document count, each stem's document frequency
and the mean term count from the documents it receives. Those documents are the
request's index: records in the authorized scopes, sources whose bytes are still
available, and the assertions the temporal mode selects. Statistics therefore
follow every rule that already decides what may be indexed, and they are
rebuilt and cached under the same key as the index (revision, scope,
authorization, eligibility generation, temporal mode). No statistic is kept
across workspaces, scopes or generations.

The extra pass is part of building each document, so work accounting is
unchanged: one unit per record, source read and assertion while building, and
one unit per document while ranking.

### The score

For the distinct query stems `q`:

    score(d) = Σ_{t ∈ q ∩ d} idf(t) · tf · (k1 + 1) / (tf + k1 · (1 − b + b · |d| / avg))
    idf(t)   = ln(1 + (N − n_t + 0.5) / (n_t + 0.5))
    lexical  = score(d) / Σ_{t ∈ q} idf(t) · (k1 + 1)  +  1 if d contains the whole query

with k1 = 1.2 and b = 0.25. The IDF form is the one Lucene uses: it is always
positive, so every matching document scores above zero and a one-document
index still ranks. Dividing by the query's largest possible score keeps the
lexical component between 0 and 1, so the existing guarantee that a full-query
phrase match outranks every non-phrase match holds by adding 1 rather than 0.5.
Ties keep the existing identifier order.

### Parameter choice and its evidence

k1 1.2 is the usual default. b was chosen among 0, 0.25, 0.5 and 0.75 on the
replica (NDCG@10, stems, no stop-word removal):

| b | LME_S session | LME_S turn | LoCoMo | LMEB LongMemEval | REALTALK | TMD | ConvoMem | MemBench |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0.880 | 0.670 | 0.423 | 0.677 | 0.345 | 0.152 | 0.662 | 0.579 |
| 0.25 | 0.890 | 0.717 | 0.417 | 0.728 | 0.355 | 0.179 | 0.635 | 0.578 |
| 0.5 | 0.894 | 0.721 | 0.413 | 0.751 | 0.358 | 0.185 | 0.604 | 0.575 |
| 0.75 | 0.897 | 0.716 | 0.406 | 0.761 | 0.355 | 0.188 | 0.569 | 0.572 |

The means over the eight runs are 0.549, 0.562, 0.563 and 0.558. b 0.25 is
chosen because Mneme indexes records of very different lengths (three-word path
hints, short claims, whole notes): strong normalisation favours short records
for being short, and none lets long notes win on length alone. The choice was made on
the same benchmarks the results are reported on; there is no held-out set, and
the documentation says so.

### Version

`LEXICAL_INDEX_VERSION` becomes `mneme-lexical-bm25-v2`; every lexical mode
report carries it.

### Benchmark harness

`bm25-alphanumeric` is replaced by `bm25-mneme-terms`, the ported `rank_bm25`
scorer over `mneme_recall::lexical_terms`, so the same-term comparison measures
weighting alone. `bm25-split-space` (the LongMemEval paper's baseline) is
unchanged.

## Result

Measured after implementation on the same benchmarks
([Retrieval benchmarks](../../../../docs/benchmarks.md)): lexical NDCG@10 rose
significantly on six of eight runs (+0.098 to +0.301) and did not move on TMD
or ConvoMem. It is tied with BM25 over the same terms on three runs, ahead on
ConvoMem, and behind by 0.010 to 0.042 on four. The implementation reproduced
the prototype's figures to within 0.0005. An interleaved A/B against the
previous binary found no measurable change in query or index-build time.
Opt-in fused mode now ranks below lexical alone on four runs; fusion is
unchanged by this change.

## Non-claims

- The stemmer is English. Other languages are stemmed by English rules on both
  sides, so matching stays consistent but may conflate unrelated words.
- In a workspace of a few documents, rarity has little to measure; the score
  then behaves much like the previous share of matched words.
- Vector mode, fusion, packing, excerpts and budgets are unchanged.
- The measured improvement is ranking quality on public benchmarks, not answer
  accuracy.
