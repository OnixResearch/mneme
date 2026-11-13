# Auxiliary fusion design

The current vector mode is hashed character trigrams, not a semantic embedding.
Use weighted reciprocal-rank fusion with k=60: lexical and structured weight
1; vector weight 0.25 if a nonempty lexical ranking participates, otherwise 1.
Retain stable candidate-ID tie breaking and raw per-mode scores. Rank scores
are not probabilities or evidence of truth.

The quarter weight was fixed before the new SciFact test run. A replay over
complete existing LongMemEval rankings changed session NDCG@10 from 0.8270 to
0.8735 and turn NDCG@10 from 0.6659 to 0.7036. Those are development results,
not held-out evidence. Lexical-only remained higher at 0.8898 and 0.7170.
The replay preserves duplicate upstream corpus identifiers as distinct source
occurrences and reproduces all 838 existing baseline NDCG@10 values exactly.

Do not tune against SciFact test labels. Compare the fixed policy, equal RRF,
lexical, and vector using identical full corpora and qrels. Keep lexical-only
as default regardless. Before the test, the acceptance rule is a nonnegative
paired mean NDCG@10 change versus equal RRF and a 2,000-resample bootstrap 95%
lower bound no worse than -0.01. Also compare with a deterministic shuffled
vector-ranking control; its result is diagnostic, not another tuning target.
If refused, do not tune on this test. NFCorpus is reserved as an untouched next
domain. Reject a candidate that fails the independent comparison
instead of hiding the result. No score calibration is inferred from unrelated
raw lexical and trigram scales.

The floating-point relevance calculation stays in recall, not the decision
kernel. Existing kernel-owned admission, budget, visibility and completeness
decisions are unchanged.
