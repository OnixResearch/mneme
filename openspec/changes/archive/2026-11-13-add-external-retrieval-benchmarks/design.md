# Design: external retrieval benchmarks

## Context

`mneme-eval` scores recall on authored synthetic histories of at most sixteen
events. LongMemEval (500 questions over chat histories of about 50 sessions)
and LMEB (memory retrieval tasks with per-scene candidate sets) label the
evidence for every query, so ranking quality can be measured without a reader.
The reference harnesses are Python: LongMemEval's `run_retrieval.py` with
`rank_bm25`, and LMEB's MTEB tasks with `bm25s` and `pytrec_eval`.

## Decisions

### One scratch workspace per question or scene

A LongMemEval question carries its own haystack and an LMEB scene its own
candidate set, so each gets a fresh workspace in a temporary directory. The
corpus is committed in one `CommitCommand`: one `SourceRevision` per document,
built with `mneme_memory::build_source`, media type `text/plain`, no entity
and no path hint. A path hint would add a second indexed document per source
whose text is the benchmark identifier, and an entity would add a third; both
would change what recall ranks. Record and revision identifiers are the
document's position, so the mapping back to corpus identifiers is a table, not
a parse.

One `mneme_recall::Service` serves every query of a workspace, so the index is
built once per scene. Each query asks for every document (`max_items` is the
corpus size), the smallest quote (32 bytes) and a context budget that fits
them, so packing never cuts the ranking. Three configurations are run: lexical,
vector (character trigrams) and both fused by recall's reciprocal-rank fusion.

### A Mneme ranking is what recall returned

Recall returns only documents that share a term (lexical) or a trigram
(vector) with the query. The ranking is the returned source candidates in
order; documents not returned are not ranked. Appending them in corpus order
would invent an order Mneme never produced. The report keeps the returned
count per query so the effect is visible.

### BM25 is a port of the reference scorer

`rank_bm25` 0.2.2 `BM25Okapi` is ported literally: document frequency over the
corpus, `idf = ln(N - n + 0.5) - ln(n + 0.5)`, negative values replaced by
`epsilon` times the mean idf (summed in first-appearance order), and the score
accumulated query token by query token in the same operation order. The
LongMemEval tokeniser is `text.split(' ')`, which matches Python's
`str.split(" ")`. The second tokeniser is Mneme's: lowercase runs of
alphanumeric characters. BM25 ranks every document, ties broken by corpus
order. NumPy's unstable `argsort` breaks ties differently, so the reference
and the port can differ only where scores tie.

For LMEB the BM25 index covers the subset's whole corpus, as the reference
does, and the ranking is then restricted to the scene's candidates.

### Metrics are literal ports

LongMemEval: `dcg` leaves the first position undiscounted and divides
position i by log2(i); NDCG's ideal ranking sorts every corpus label;
`recall_all` of an empty label set is 1; the turn-to-session conversion strips
the turn suffix and grows the cut-off until k distinct sessions appear or the
corpus is exhausted. Abstention questions (`_abs`) and questions with no
labelled user turn keep their rows and are left out of the averages.

LMEB: nDCG uses gains from the graded labels and the discount log2(i + 1),
recall divides by the number of relevant documents, and capped recall divides
by min(relevant, k). The average covers every query with a relevant document;
a query with no result scores 0. MTEB's average skips queries without results,
so the report also counts them.

### Reports and provenance

`mneme.benchmark-report` version 1 embeds a retrieval-protocol
`mneme.external-benchmark-adapter` declaration (dataset revision, reference
harness revision, preprocessing, data-use constraints), the digest and size of
every file read, the binary version, the retriever configurations including
recall's index and fusion versions, per-retriever averages overall and by
question type or subset, timing samples, and one row per query with status,
returned count, ranking (to a requested depth) and metrics.

### Verification

The datasets are not in the repository, so the tests run both adapters end to
end on miniature datasets in each format, and check the metrics and BM25 on
hand-computed cases. Agreement with the reference implementations on the real
datasets is checked outside the repository and recorded in the benchmark
document with the pins it used.

## Non-claims

The runs measure ranking only. They are not question-answering accuracy and are
not comparable with LongMemEval or LoCoMo QA leaderboards. The LongMemEval
paper reports retrieval on LongMemEval_M with the original release; these
runs use the cleaned release.
