# Tasks: add-external-retrieval-benchmarks

## 1. Harness

- [x] 1.1 Port the LongMemEval and LMEB retrieval metrics and test them on hand-computed rankings.
- [x] 1.2 Port the reference BM25 scorer with both tokenisers and test it on hand-computed scores.
- [x] 1.3 Rank a corpus with production recall from a scratch workspace of source revisions.
- [x] 1.4 Add the LongMemEval adapter at session and turn granularity.
- [x] 1.5 Add the LMEB adapter for task-level and subset-level corpora with scene candidates.
- [x] 1.6 Write `mneme.benchmark-report`, add the `mneme eval benchmark` commands, and extend the adapter declaration with LMEB and the retrieval protocol.

## 2. Verification

- [x] 2.1 Run both adapters end to end on miniature datasets in the tests.
- [x] 2.2 Check the metrics and BM25 against the reference implementations on the real datasets and record the differences.
- [x] 2.3 Run LongMemEval_S and the LMEB dialogue tasks and record pins, results and timings.
- [x] 2.4 Run the workspace gates and record the results.
