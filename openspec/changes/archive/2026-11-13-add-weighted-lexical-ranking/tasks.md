# Tasks: add-weighted-lexical-ranking

## 1. Ranking

- [x] 1.1 Index English Snowball stems with their counts and each document's term count.
- [x] 1.2 Compute document frequencies and the mean term count with every index, from exactly its documents.
- [x] 1.3 Score lexical candidates with the normalised BM25 sum and keep exact phrase matches first.
- [x] 1.4 Name the new index version in every lexical mode report.

## 2. Evidence

- [x] 2.1 Add the `recall/ranking` acceptance suite: rarity weighting, inflected forms, statistics unchanged by another scope and by a forgotten source, phrase precedence.
- [x] 2.2 Compare the benchmark harness's BM25 with Mneme over Mneme's own terms.
- [x] 2.3 Re-run LongMemEval_S and the LMEB dialogue tasks, check the reports against the reference code, and record before and after.
- [x] 2.4 Run the workspace gates and record the results.
