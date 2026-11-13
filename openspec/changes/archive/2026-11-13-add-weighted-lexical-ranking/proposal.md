# Add weighted lexical ranking

## Why

Lexical recall scores a document by the share of distinct query words it
contains, plus a bonus for the exact phrase. Every word counts the same, so
"what", "did" and "my" outweigh the one name the question is about, and
"joined" never matches "join". On the
[retrieval benchmarks](../../../../docs/benchmarks.md) this ranked evidence below
BM25 over the same words on LongMemEval_S and on five of six LMEB dialogue
tasks. A replica of the score that reproduced every recorded per-query result
showed that weighting words by rarity recovers most of the gap and that
stemming adds a smaller, consistent gain.

## What Changes

- Lexical terms become English Snowball stems of the lowercase alphanumeric
  runs, kept with their counts.
- Each index computes document frequencies and the mean document length over
  exactly the documents it holds, which are already limited to the request's
  authorized scopes and to sources that are still available.
- A document's lexical score becomes a BM25 sum over the distinct query terms
  it contains (k1 1.2, b 0.25, IDF `ln(1 + (N − n + 0.5)/(n + 0.5))`),
  normalised by the query's largest possible score, with a full-query phrase
  match still ranking above every other match.
- The lexical index version becomes `mneme-lexical-bm25-v2`.
- The benchmark harness compares Mneme with BM25 over Mneme's own terms
  (`bm25-mneme-terms`), so the same-term comparison stays exact.

## Capabilities

### New Capabilities

- `lexical-relevance`: how lexical recall weights and matches query terms, and
  which documents its statistics may come from.

### Modified Capabilities

- `external-retrieval-benchmarks`: the same-term BM25 baseline reads Mneme's
  lexical terms from `mneme_recall::lexical_terms`, because those terms are now
  stems.

The `memory-retrieval` requirements still hold unchanged: only authorized
sources take part in scores, ties keep a stable order, and the index version
names the ranking configuration.

## Impact

Prerequisites: `add-canonical-workspace`, `add-evidence-memory`,
`add-retention-and-retraction`, `add-hybrid-recall`,
`add-external-retrieval-benchmarks`.

One new dependency, `rust-stemmers` 1.2.0 (MIT/BSD-3-Clause, no `unsafe`),
for the Snowball English stemmer. Lexical rankings change for every caller
that uses lexical mode: the agent API (its default mode), consolidation
candidate selection and the desktop recall panel. Work accounting, budgets and
the vector and structured modes are unchanged.
